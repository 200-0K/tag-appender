//! Draws the layers of a Photoshop file, so that some can be hidden or made fainter.
//!
//! Every picture is made in strips. A strip only reads the rows it needs, so a file with many large layers takes
//! little memory. For the screen, a smaller copy of each layer is kept, so that a change shows at once.

use super::blend::Blend;
use super::decode::{room, to_srgb, Size};
use super::psd::{find_resource, number, take, unpack, COLOUR_PROFILE, CUT_SHORT, MAX_PIXELS};
use anyhow::{bail, ensure, Context, Result};
use image::RgbaImage;
use rayon::prelude::*;
use serde::Serialize;
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;

/// Rows that are drawn at once.
const STRIP: i32 = 64;
/// Photoshop has 10 levels of groups at most. Damaged files must not use up the stack.
const DEEPEST: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    fn width(&self) -> usize {
        (self.right as i64 - self.left as i64).max(0) as usize
    }

    fn height(&self) -> usize {
        (self.bottom as i64 - self.top as i64).max(0) as usize
    }

    fn pixels(&self) -> usize {
        self.width() * self.height()
    }

    fn overlap(&self, other: &Area) -> Option<Area> {
        let area = Area {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        };
        (area.left < area.right && area.top < area.bottom).then_some(area)
    }
}

/// How the bytes of a channel are stored.
#[derive(Debug)]
enum Rows {
    Plain,
    /// Where each row ends, counted from the start of the first one.
    Packed(Vec<u64>),
    /// Can only be read from the start, so it is read once as a whole.
    Zipped {
        len: u64,
        differences: bool,
        all: OnceLock<Vec<u8>>,
    },
}

#[derive(Debug)]
struct Channel {
    area: Area,
    start: u64,
    rows: Rows,
}

#[derive(Debug)]
struct Mask {
    channel: Channel,
    /// What it is outside of its area.
    outside: f32,
    density: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum What {
    Group,
    Picture,
    /// Changes the colours below it.
    Adjustment,
}

#[derive(Debug)]
pub struct Layer {
    pub name: String,
    pub what: What,
    pub visible: bool,
    pub opacity: u8,
    /// Only shows where the layer below it does.
    pub clipped: bool,
    /// Layers that are clipped to this one mix with everything below it, and not only with its own colours.
    mixes_clipped: bool,
    /// What cannot be drawn like Photoshop does.
    pub inexact: Option<&'static str>,
    fill: f32,
    blend: Blend,
    /// The layers of a group are drawn as if it was not there.
    through: bool,
    colours: Vec<Channel>,
    alpha: Option<Channel>,
    mask: Option<Mask>,
    /// From the bottom to the top, like in the file.
    pub children: Vec<usize>,
}

/// How a layer is to be drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub visible: bool,
    pub opacity: u8,
}

#[derive(Debug)]
pub struct Layers {
    file: File,
    pub size: Size,
    depth: usize,
    mode: u16,
    profile: Option<Vec<u8>>,
    pub layers: Vec<Layer>,
    /// The outermost layers, from the bottom to the top.
    pub roots: Vec<usize>,
}

/// Colours and how much they cover, for every pixel of an area.
struct Pixels {
    area: Area,
    colours: Vec<[f32; 4]>,
    alpha: Vec<f32>,
}

impl Pixels {
    fn clear(area: Area) -> Self {
        Pixels { area, colours: vec![[0.0; 4]; area.pixels()], alpha: vec![0.0; area.pixels()] }
    }

    fn copy(&self) -> Self {
        Pixels { area: self.area, colours: self.colours.clone(), alpha: self.alpha.clone() }
    }

    fn part(&self, area: Area) -> Self {
        let mut part = Pixels { area, colours: Vec::with_capacity(area.pixels()), alpha: Vec::with_capacity(area.pixels()) };
        for places in rows_of(self.area, area) {
            part.colours.extend_from_slice(&self.colours[places.clone()]);
            part.alpha.extend_from_slice(&self.alpha[places]);
        }
        part
    }

    /// Puts a part back.
    fn replace(&mut self, part: &Pixels) {
        for (row, places) in rows_of(self.area, part.area).enumerate() {
            let from = row * part.area.width()..(row + 1) * part.area.width();
            self.colours[places.clone()].copy_from_slice(&part.colours[from.clone()]);
            self.alpha[places].copy_from_slice(&part.alpha[from]);
        }
    }

    /// Takes a part of the change since `before` back. `much` says how much of it stays.
    fn lessen(&mut self, before: &Pixels, much: impl Fn(usize) -> f32) {
        for at in 0..self.alpha.len() {
            let much = much(at);
            let (old, new) = (before.alpha[at] * (1.0 - much), self.alpha[at] * much);
            let alpha = old + new;
            // Not a number where nothing is.
            if alpha > 0.0 {
                for (c, was) in self.colours[at].iter_mut().zip(before.colours[at]) {
                    *c = (was * old + *c * new) / alpha;
                }
            }
            self.alpha[at] = if alpha > 0.0 { alpha } else { 0.0 };
        }
    }
}

/// Goes through the places that `inner` has within the rows of `outer`.
fn rows_of(outer: Area, inner: Area) -> impl Iterator<Item = Range<usize>> {
    let (wide, from) = (outer.width(), (inner.left - outer.left) as usize);
    (inner.top - outer.top..inner.bottom - outer.top).map(move |y| {
        let start = y as usize * wide + from;
        start..start + inner.width()
    })
}

/// Gives the pixels of a layer, each with its mask already taken into account.
trait Source: Sync {
    fn pixels(&self, layer: usize, area: Area) -> Result<Option<Pixels>>;
    /// The mask of a group.
    fn mask(&self, layer: usize, area: Area) -> Result<Option<Vec<f32>>>;
}

impl Layers {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = BufReader::new(File::open(path)?);
        let r = &mut file;
        ensure!(take(r, 4)? == b"8BPS", "This is not a Photoshop file.");
        let big = number(r, 2)? == 2;
        take(r, 8)?;
        let (height, width) = (number(r, 4)?, number(r, 4)?);
        let (depth, mode) = (number(r, 2)?, number(r, 2)? as u16);
        ensure!(width > 0 && height > 0 && width.saturating_mul(height) <= MAX_PIXELS, "This picture is too large to show.");
        ensure!(depth == 8 || depth == 16, "The layers of 32 bit files cannot be drawn.");
        ensure!(matches!(mode, 1 | 3 | 4), "The layers of files in this colour mode cannot be drawn.");
        let len = number(r, 4)? as i64;
        r.seek_relative(len)?;
        let len = number(r, 4)?;
        let resources = take(r, len)?;
        let profile = find_resource(&resources, COLOUR_PROFILE).filter(|_| mode == 3).map(<[u8]>::to_vec);
        let word = if big { 8 } else { 4 };
        let end = number(r, word)? as u64;
        ensure!(end > 0, "This file has no layers.");
        let end = r.stream_position()?.checked_add(end).context(CUT_SHORT)?;
        let len = number(r, word)? as u64;
        let mut start = r.stream_position()?;
        if len == 0 {
            start = find_deep_layers(r, end, big)?.context("This file has no layers.")?;
        }
        r.seek(SeekFrom::Start(start))?;
        let records = read_records(r, big)?;
        let (layers, roots) = arrange(r, records, big)?;
        ensure!(!layers.is_empty(), "This file has no layers.");
        Ok(Layers { file: file.into_inner(), size: (width as u32, height as u32), depth, mode, profile, layers, roots })
    }

    /// How the layers look in the file.
    pub fn looks(&self) -> Vec<Look> {
        self.layers.iter().map(|l| Look { visible: l.visible, opacity: l.opacity }).collect()
    }

    fn whole(&self) -> Area {
        Area { left: 0, top: 0, right: self.size.0 as i32, bottom: self.size.1 as i32 }
    }

    /// Draws a part of the picture with every pixel.
    pub fn draw(&self, looks: &[Look], area: Area) -> Result<RgbaImage> {
        let area = area.overlap(&self.whole()).context("This is outside of the picture.")?;
        let image = self.strips(&Full(self), looks, area)?;
        Ok(match &self.profile {
            Some(profile) => to_srgb(image.into(), profile).into_rgba8(),
            None => image,
        })
    }

    fn strips(&self, source: &impl Source, looks: &[Look], area: Area) -> Result<RgbaImage> {
        ensure!(looks.len() == self.layers.len(), "These are not the layers of this file.");
        let wide = area.width();
        let mut out = room(area.pixels() * 4)?;
        out.par_chunks_mut(wide * 4 * STRIP as usize).enumerate().try_for_each(|(at, out)| {
            let top = area.top + at as i32 * STRIP;
            let strip = Area { top, bottom: (top + STRIP).min(area.bottom), ..area };
            let mut canvas = Pixels::clear(strip);
            self.compose(source, looks, &self.roots, &mut canvas, 0)?;
            for ((out, colour), alpha) in out.as_chunks_mut::<4>().0.iter_mut().zip(&canvas.colours).zip(&canvas.alpha) {
                *out = self.finish(*colour, *alpha);
            }
            anyhow::Ok(())
        })?;
        RgbaImage::from_raw(wide as u32, area.height() as u32, out).context("This picture is too large to show.")
    }

    fn finish(&self, [r, g, b, k]: [f32; 4], alpha: f32) -> [u8; 4] {
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        let colour = match self.mode {
            1 => [r; 3],
            4 => [r * k, g * k, b * k],
            _ => [r, g, b],
        };
        match byte(alpha) {
            0 => [0; 4],
            alpha => [byte(colour[0]), byte(colour[1]), byte(colour[2]), alpha],
        }
    }

    /// Draws layers onto what is there already, from the bottom to the top.
    fn compose(&self, source: &impl Source, looks: &[Look], list: &[usize], canvas: &mut Pixels, deep: usize) -> Result<()> {
        ensure!(deep < DEEPEST, "The groups in this file are nested too deeply.");
        let mut rest = list;
        while let [at, above @ ..] = rest {
            // Layers that are clipped to this one come and go with it.
            let count = above.iter().take_while(|l| self.layers[**l].clipped).count();
            let clipped;
            (clipped, rest) = above.split_at(count);
            let (layer, look) = (&self.layers[*at], looks[*at]);
            if !look.visible || look.opacity == 0 || layer.what == What::Adjustment {
                continue;
            }
            let opacity = look.opacity as f32 / 255.0;
            if layer.what == What::Group && layer.through {
                self.pass_through(source, looks, *at, opacity * layer.fill, canvas, deep)?;
                if clipped.iter().any(|c| looks[*c].visible) {
                    // The clipped layers show where the group would if it was drawn by itself.
                    let own = self.group(source, looks, *at, canvas.area, deep)?;
                    let before = canvas.copy();
                    canvas.alpha.fill(1.0);
                    self.compose_clipped(source, looks, clipped, canvas, deep)?;
                    canvas.alpha.copy_from_slice(&before.alpha);
                    // What it adds to the picture, of all that is there now.
                    canvas.lessen(&before, |at| (own.alpha[at] * opacity * layer.fill / before.alpha[at]).min(1.0));
                }
                continue;
            }
            let own = if layer.what == What::Group {
                Some(self.group(source, looks, *at, canvas.area, deep)?)
            } else {
                source.pixels(*at, canvas.area)?
            };
            let Some(mut own) = own else { continue };
            if layer.mixes_clipped && clipped.iter().any(|c| looks[*c].visible) {
                // As if this layer was everywhere, and then only where it really is.
                let before = canvas.part(own.area);
                let mut all = before.copy();
                let everywhere = vec![1.0; own.alpha.len()];
                layer.blend.draw(canvas_rows(&mut all, own.area), &own.colours, &everywhere, own.area.width(), 1.0, layer.fill);
                self.compose_clipped(source, looks, clipped, &mut all, deep)?;
                all.lessen(&before, |at| own.alpha[at] * opacity);
                canvas.replace(&all);
                continue;
            }
            if !clipped.is_empty() {
                // They change its colours, but not where it shows.
                let alpha = std::mem::replace(&mut own.alpha, vec![1.0; own.area.pixels()]);
                self.compose_clipped(source, looks, clipped, &mut own, deep)?;
                own.alpha = alpha;
            }
            layer.blend.draw(canvas_rows(canvas, own.area), &own.colours, &own.alpha, own.area.width(), opacity, layer.fill);
        }
        Ok(())
    }

    /// A group by itself, on nothing.
    fn group(&self, source: &impl Source, looks: &[Look], group: usize, area: Area, deep: usize) -> Result<Pixels> {
        let mut own = Pixels::clear(area);
        self.compose(source, looks, &self.layers[group].children, &mut own, deep + 1)?;
        if let Some(mask) = source.mask(group, area)? {
            own.alpha.iter_mut().zip(mask).for_each(|(a, m)| *a *= m);
        }
        Ok(own)
    }

    fn compose_clipped(
        &self,
        source: &impl Source,
        looks: &[Look],
        list: &[usize],
        onto: &mut Pixels,
        deep: usize,
    ) -> Result<()> {
        list.iter().try_for_each(|at| self.compose(source, looks, std::slice::from_ref(at), onto, deep))
    }

    fn pass_through(
        &self,
        source: &impl Source,
        looks: &[Look],
        group: usize,
        opacity: f32,
        canvas: &mut Pixels,
        deep: usize,
    ) -> Result<()> {
        let children = &self.layers[group].children;
        let mask = source.mask(group, canvas.area)?;
        if mask.is_none() && opacity == 1.0 {
            return self.compose(source, looks, children, canvas, deep + 1);
        }
        let before = canvas.copy();
        self.compose(source, looks, children, canvas, deep + 1)?;
        canvas.lessen(&before, |at| opacity * mask.as_ref().map_or(1.0, |m| m[at]));
        Ok(())
    }

    fn read(&self, channel: &Channel, rows: Range<usize>) -> Result<Vec<u8>> {
        let wide = channel.area.width() * self.depth / 8;
        let bytes = |from: u64, to: u64| {
            let mut data = vec![0; to.saturating_sub(from) as usize];
            read_at(&self.file, &mut data, channel.start + from).context(CUT_SHORT).map(|()| data)
        };
        match &channel.rows {
            Rows::Plain => bytes((rows.start * wide) as u64, (rows.end * wide) as u64),
            Rows::Packed(ends) => {
                let end = |row: usize| if row == 0 { 0 } else { ends[row - 1] };
                let first = end(rows.start);
                let data = bytes(first, end(rows.end))?;
                let mut out = Vec::with_capacity(rows.len() * wide);
                for (count, row) in rows.enumerate() {
                    unpack(&data[(end(row) - first) as usize..(end(row + 1) - first) as usize], &mut out);
                    out.resize((count + 1) * wide, 0);
                }
                Ok(out)
            }
            Rows::Zipped { len, differences, all } => {
                if all.get().is_none() {
                    let mut data = vec![];
                    let most = (wide * channel.area.height()) as u64;
                    flate2::read::ZlibDecoder::new(Cursor::new(bytes(0, *len)?)).take(most).read_to_end(&mut data)?;
                    data.resize(most as usize, 0);
                    if *differences {
                        data.par_chunks_mut(wide.max(1)).for_each(|row| add_up(row, self.depth));
                    }
                    let _ = all.set(data);
                }
                Ok(all.get().context(CUT_SHORT)?[rows.start * wide..rows.end * wide].to_vec())
            }
        }
    }

    /// Puts the values of a channel where they belong in an area. `put` gets the place and the value.
    fn values(&self, channel: &Channel, area: Area, mut put: impl FnMut(usize, f32)) -> Result<()> {
        let Some(part) = area.overlap(&channel.area) else { return Ok(()) };
        let first = (part.top - channel.area.top) as usize;
        let data = self.read(channel, first..first + part.height())?;
        let (bytes, wide) = (self.depth / 8, channel.area.width());
        let left = (part.left - channel.area.left) as usize;
        for (row, places) in data.chunks_exact(wide * bytes).zip(rows_of(area, part)) {
            let row = &row[left * bytes..][..part.width() * bytes];
            if bytes == 1 {
                places.zip(row).for_each(|(at, v)| put(at, *v as f32 / 255.0));
            } else {
                places.zip(row.as_chunks::<2>().0).for_each(|(at, v)| put(at, u16::from_be_bytes(*v) as f32 / 65535.0));
            }
        }
        Ok(())
    }
}

/// The rows of the canvas that a layer covers.
fn canvas_rows(canvas: &mut Pixels, area: Area) -> impl Iterator<Item = (&mut [[f32; 4]], &mut [f32])> {
    let (outer, wide) = (canvas.area, canvas.area.width());
    let from = (area.left - outer.left) as usize;
    let skip = (area.top - outer.top) as usize;
    let colours = canvas.colours.chunks_mut(wide).skip(skip).take(area.height());
    let alpha = canvas.alpha.chunks_mut(wide).skip(skip).take(area.height());
    colours.zip(alpha).map(move |(c, a)| (&mut c[from..from + area.width()], &mut a[from..from + area.width()]))
}

/// Every pixel, straight from the file.
struct Full<'a>(&'a Layers);

impl Source for Full<'_> {
    fn pixels(&self, layer: usize, area: Area) -> Result<Option<Pixels>> {
        let (all, layer) = (self.0, &self.0.layers[layer]);
        let Some(part) = layer.colours.first().and_then(|c| c.area.overlap(&area)) else { return Ok(None) };
        let mut own = Pixels::clear(part);
        for (which, channel) in layer.colours.iter().enumerate() {
            all.values(channel, part, |at, v| own.colours[at][which] = v)?;
        }
        match &layer.alpha {
            Some(channel) => all.values(channel, part, |at, v| own.alpha[at] = v)?,
            None => own.alpha.fill(1.0),
        }
        if let Some(mask) = all.mask_of(layer, part)? {
            own.alpha.iter_mut().zip(mask).for_each(|(a, m)| *a *= m);
        }
        Ok(Some(own))
    }

    fn mask(&self, layer: usize, area: Area) -> Result<Option<Vec<f32>>> {
        self.0.mask_of(&self.0.layers[layer], area)
    }
}

impl Layers {
    fn mask_of(&self, layer: &Layer, area: Area) -> Result<Option<Vec<f32>>> {
        let Some(mask) = &layer.mask else { return Ok(None) };
        let mut values = vec![mask.outside; area.pixels()];
        self.values(&mask.channel, area, |at, v| values[at] = v)?;
        if mask.density < 1.0 {
            values.iter_mut().for_each(|v| *v = 1.0 - mask.density * (1.0 - *v));
        }
        Ok(Some(values))
    }
}

#[cfg(unix)]
fn read_at(file: &File, buffer: &mut [u8], at: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, buffer, at)
}

#[cfg(windows)]
fn read_at(file: &File, mut buffer: &mut [u8], mut at: u64) -> std::io::Result<()> {
    while !buffer.is_empty() {
        match std::os::windows::fs::FileExt::seek_read(file, buffer, at)? {
            0 => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            n => (buffer, at) = (&mut buffer[n..], at + n as u64),
        }
    }
    Ok(())
}

/// Each value was stored as the difference to the one before it.
fn add_up(row: &mut [u8], depth: usize) {
    if depth == 8 {
        let mut sum = 0u8;
        row.iter_mut().for_each(|v| (sum, *v) = (sum.wrapping_add(*v), sum.wrapping_add(*v)));
    } else {
        let mut sum = 0u16;
        for v in row.as_chunks_mut::<2>().0 {
            sum = sum.wrapping_add(u16::from_be_bytes(*v));
            *v = sum.to_be_bytes();
        }
    }
}

/// Files with 16 bit keep their layers in a block after the usual place.
fn find_deep_layers(r: &mut BufReader<File>, end: u64, big: bool) -> Result<Option<u64>> {
    // The settings for all masks.
    let len = number(r, 4)? as i64;
    r.seek_relative(len)?;
    while r.stream_position()? + 12 <= end {
        let head = take(r, 8)?;
        if !matches!(&head[..4], b"8BIM" | b"8B64") {
            break;
        }
        let len = number(r, length_size(&head[4..], big))? as u64;
        let start = r.stream_position()?;
        if &head[4..] == b"Lr16" {
            return Ok((len > 0).then_some(start));
        }
        r.seek(SeekFrom::Start(start.checked_add(len.next_multiple_of(4)).context(CUT_SHORT)?))?;
    }
    Ok(None)
}

/// In large files, the length of some blocks takes 8 bytes.
fn length_size(key: &[u8], big: bool) -> usize {
    const LONG: [&[u8]; 13] =
        [b"LMsk", b"Lr16", b"Lr32", b"Layr", b"Mt16", b"Mt32", b"Mtrn", b"Alph", b"FMsk", b"lnk2", b"FEid", b"FXid", b"PxSD"];
    if big && LONG.contains(&key) {
        8
    } else {
        4
    }
}

struct Record {
    area: Area,
    channels: Vec<(i16, u64)>,
    blend: [u8; 4],
    opacity: u8,
    clipped: bool,
    hidden: bool,
    extra: Extra,
}

/// What is said about a layer after the numbers that every one has.
#[derive(Default)]
struct Extra {
    name: String,
    fill: Option<u8>,
    /// 1 and 2 are groups, and 3 is where the layers of one begin.
    divider: u32,
    group_blend: Option<[u8; 4]>,
    mask: Option<MaskRecord>,
    adjustment: bool,
    /// Filled with a colour, a gradient or a pattern. Its shape can be a path.
    filled: bool,
    /// Its shape is a path, which may not be drawn in any channel.
    path: bool,
    clipped_apart: bool,
    inexact: Option<&'static str>,
}

struct MaskRecord {
    area: Area,
    outside: u8,
    disabled: bool,
    density: u8,
    /// Drawn by Photoshop from the path.
    from_path: bool,
    soft: bool,
}

fn read_area(r: &mut impl Read) -> Result<Area> {
    let mut side = || number(r, 4).map(|n| n as u32 as i32);
    Ok(Area { top: side()?, left: side()?, bottom: side()?, right: side()? })
}

fn read_records(r: &mut (impl Read + Seek), big: bool) -> Result<Vec<Record>> {
    let count = (number(r, 2)? as u16 as i16).unsigned_abs() as usize;
    let mut records = Vec::with_capacity(count);
    for _ in 0..count {
        let area = read_area(r)?;
        let channels = number(r, 2)?;
        ensure!(channels <= 60, "This Photoshop file is damaged.");
        let channels = (0..channels)
            .map(|_| Ok((number(r, 2)? as u16 as i16, number(r, if big { 8 } else { 4 })? as u64)))
            .collect::<Result<Vec<_>>>()?;
        let head = take(r, 12)?;
        ensure!(&head[..4] == b"8BIM", "This Photoshop file is damaged.");
        let len = number(r, 4)?;
        let real_mask = channels.iter().any(|(id, _)| *id == -3);
        let extra = read_extra(&take(r, len)?, big, real_mask)?;
        records.push(Record {
            area,
            channels,
            blend: [head[4], head[5], head[6], head[7]],
            opacity: head[8],
            clipped: head[9] != 0,
            hidden: head[10] & 2 != 0,
            extra,
        });
    }
    Ok(records)
}

fn read_extra(data: &[u8], big: bool, real_mask: bool) -> Result<Extra> {
    let mut extra = Extra::default();
    let r = &mut Cursor::new(data);
    let len = number(r, 4)?;
    extra.mask = read_mask(&take(r, len)?, real_mask)?;
    let len = number(r, 4)?;
    let ranges = take(r, len)?;
    // Each pair says which brightness of this layer and of the ones below it shows.
    if ranges.as_chunks::<4>().0.iter().any(|range| *range != [0, 0, 255, 255]) {
        extra.inexact = Some("Blend If");
    }
    let len = number(r, 1)?;
    let name = take(r, len)?;
    extra.name = crate::text::decode(&name, true);
    // The name and its length take a multiple of four bytes together.
    take(r, (len + 1).next_multiple_of(4) - len - 1)?;
    while let Ok(head) = take(r, 8) {
        if !matches!(&head[..4], b"8BIM" | b"8B64") {
            break;
        }
        let len = number(r, length_size(&head[4..], big))?;
        let Ok(block) = take(r, len) else { break };
        read_block(&head[4..], &block, &mut extra);
        if len % 2 == 1 {
            let _ = take(r, 1);
        }
    }
    Ok(extra)
}

fn read_block(key: &[u8], block: &[u8], extra: &mut Extra) {
    let word = |at: usize| block.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    match key {
        b"luni" => {
            let letters = block.get(4..).unwrap_or_default().as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes(*b));
            let letters: Vec<u16> = letters.take(word(0).unwrap_or(0) as usize).collect();
            extra.name = String::from_utf16_lossy(&letters).trim_end_matches('\0').to_owned();
        }
        b"SoCo" | b"GdFl" | b"PtFl" | b"vscg" => extra.filled = true,
        b"vmsk" | b"vsms" => extra.path = word(4).is_some_and(|flags| flags & 4 == 0) && block.len() > 8 + 2 * 26,
        b"clbl" => extra.clipped_apart = block.first() == Some(&0),
        b"tsly" if block.first() == Some(&0) => extra.inexact = Some("Transparency Shapes Layer"),
        b"artb" => extra.inexact = Some("Artboard"),
        b"iOpa" => extra.fill = block.first().copied(),
        b"lsct" | b"lsdk" => {
            extra.divider = word(0).unwrap_or(0);
            extra.group_blend = block.get(8..12).and_then(|b| b.try_into().ok());
        }
        b"levl" | b"curv" | b"brit" | b"CgEd" | b"expA" | b"hue2" | b"hue " | b"vibA" | b"blnc" | b"blwh" | b"phfl" | b"mixr"
        | b"clrL" | b"nvrt" | b"post" | b"thrs" | b"grdm" | b"selc" => {
            extra.adjustment = true;
            extra.inexact = Some("Adjustment");
        }
        // Whether effects are on is written in the block, right after the number of its version.
        b"lfx2" | b"lmfx" | b"lfxs" if has_effects(block) => extra.inexact = Some("Effects"),
        b"knko" if block.first().is_some_and(|v| *v != 0) => extra.inexact = Some("Knockout"),
        _ => {}
    }
}

/// Effects are switched on one by one, and all together with `masterFXSwitch`.
fn has_effects(block: &[u8]) -> bool {
    let on = |from: usize, key: &[u8]| {
        let rest = &block[from..];
        let at = rest.windows(key.len()).position(|w| w == key)? + key.len();
        Some((from + at, rest.get(at..at + 4) == Some(b"bool") && rest.get(at + 4) == Some(&1)))
    };
    if on(0, b"masterFXSwitch").is_some_and(|(_, on)| !on) {
        return false;
    }
    let mut from = 0;
    while let Some((next, is_on)) = on(from, b"enab") {
        if is_on {
            return true;
        }
        from = next;
    }
    false
}

/// With `real`, the mask has two parts. The stored one is then both of them together.
fn read_mask(data: &[u8], real: bool) -> Result<Option<MaskRecord>> {
    if data.len() < 18 {
        return Ok(None);
    }
    let r = &mut Cursor::new(data);
    let area = read_area(r)?;
    let (outside, flags) = (data[16], data[17]);
    // Settings for the pixels and for the path of the mask, each only there if its bit is set.
    let from_path = flags & 8 != 0;
    let (mut density, mut soft) = (255, false);
    let settings = data.get(if real { 36 } else { 18 }..).and_then(<[u8]>::split_first);
    if let Some((which, mut rest)) = settings.filter(|_| flags & 16 != 0) {
        for (bit, len) in [(1, 1), (2, 8), (4, 1), (8, 8)] {
            let Some((value, after)) = rest.split_at_checked(len).filter(|_| which & bit != 0) else { continue };
            rest = after;
            match len {
                1 if (bit == 4) == from_path => density = value[0],
                1 => soft |= value[0] != 255,
                8 => soft |= value.iter().any(|b| *b != 0),
                _ => {}
            }
        }
    }
    Ok(Some(MaskRecord { area, outside, disabled: flags & 2 != 0, density, from_path, soft }))
}

/// Finds where the pixels of each layer are, and puts the layers into their groups.
fn arrange(r: &mut BufReader<File>, records: Vec<Record>, big: bool) -> Result<(Vec<Layer>, Vec<usize>)> {
    let mut layers: Vec<Layer> = vec![];
    let mut open: Vec<Vec<usize>> = vec![vec![]];
    for record in records {
        let extra = record.extra;
        let (mut colours, mut alpha, mut mask) = (vec![], None, None);
        for (id, len) in record.channels {
            let start = r.stream_position()?;
            let next = start.checked_add(len).context(CUT_SHORT)?;
            let area = if id <= -2 { extra.mask.as_ref().map(|m| m.area).unwrap_or_default() } else { record.area };
            if len > 2 && area.pixels() > 0 && id >= -2 {
                let channel = read_channel(r, area, big, len)?;
                match id {
                    0..4 => colours.push((id, channel)),
                    -1 => alpha = Some(channel),
                    -2 => mask = Some(channel),
                    _ => {}
                }
            }
            r.seek(SeekFrom::Start(next))?;
        }
        if extra.divider == 3 {
            ensure!(open.len() <= DEEPEST, "The groups in this file are nested too deeply.");
            open.push(vec![]);
            continue;
        }
        colours.sort_by_key(|(id, _)| *id);
        let group = matches!(extra.divider, 1 | 2);
        // A damaged file may close more groups than it opens.
        let children = if group && open.len() > 1 { open.pop().unwrap_or_default() } else { vec![] };
        let blend = if group { extra.group_blend.unwrap_or(record.blend) } else { record.blend };
        let known = Blend::from_key(&blend);
        let drawn = !colours.is_empty();
        let from_path = extra.mask.as_ref().is_some_and(|m| m.from_path && !m.disabled);
        let inexact = extra
            .inexact
            .or((extra.filled && !drawn).then_some("Fill"))
            .or((extra.path && !(extra.filled && drawn) && !from_path).then_some("Path"))
            .or(extra.mask.as_ref().is_some_and(|m| m.soft && !m.disabled).then_some("Soft mask"))
            .or((group && &blend == b"pass" && extra.fill.is_some_and(|f| f != 255)).then_some("Fill"))
            .or((known.is_none() && &blend != b"pass").then_some("Blend mode"))
            .or((known == Some(Blend::Dissolve)).then_some("Blend mode"));
        let mask = extra.mask.filter(|m| !m.disabled).zip(mask).map(|(about, channel)| Mask {
            channel,
            outside: about.outside as f32 / 255.0,
            density: about.density as f32 / 255.0,
        });
        layers.push(Layer {
            name: extra.name,
            what: match (group, extra.adjustment) {
                (true, _) => What::Group,
                (_, true) => What::Adjustment,
                _ => What::Picture,
            },
            visible: !record.hidden,
            opacity: record.opacity,
            clipped: record.clipped,
            inexact,
            mixes_clipped: extra.clipped_apart && !group,
            fill: extra.fill.unwrap_or(255) as f32 / 255.0,
            blend: known.unwrap_or(Blend::Normal),
            through: &blend == b"pass",
            colours: colours.into_iter().map(|(_, c)| c).collect(),
            alpha,
            mask,
            children,
        });
        let at = layers.len() - 1;
        open.last_mut().context("no list of layers")?.push(at);
    }
    // Groups that were never closed.
    let roots = open.into_iter().flatten().collect();
    Ok((layers, roots))
}

fn read_channel(r: &mut BufReader<File>, area: Area, big: bool, len: u64) -> Result<Channel> {
    ensure!(area.width() <= 300_000 && area.height() <= 300_000, "This Photoshop file is damaged.");
    let rows = match number(r, 2)? {
        0 => Rows::Plain,
        1 => {
            let size = if big { 4 } else { 2 };
            let lengths = take(r, area.height() * size)?;
            let mut end = 0;
            Rows::Packed(
                lengths
                    .chunks_exact(size)
                    .map(|n| {
                        end += n.iter().fold(0, |n, b| n << 8 | *b as u64);
                        end
                    })
                    .collect(),
            )
        }
        how @ (2 | 3) => Rows::Zipped { len: len - 2, differences: how == 3, all: OnceLock::new() },
        _ => bail!("This Photoshop compression is not supported."),
    };
    Ok(Channel { area, start: r.stream_position()?, rows })
}
