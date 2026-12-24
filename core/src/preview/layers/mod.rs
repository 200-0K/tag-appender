//! Draws the layers of a Photoshop file, so that some can be hidden or made fainter.
//!
//! Every picture is made in strips. A strip only reads the rows it needs, so a file with many large layers takes
//! little memory. For the screen, a smaller copy of each layer is kept, so that a change shows at once.
//!
//! The file is only open while it is read. Photoshop could not save it otherwise.

mod blend;
mod file;
mod screen;
mod zipped;

use super::decode::{room, to_srgb, Size};
use super::psd::{unpack, CUT_SHORT};
use anyhow::{ensure, Context, Result};
use blend::Blend;
use image::RgbaImage;
use rayon::prelude::*;
use serde::Serialize;
use std::fs::File;
use std::ops::Range;
use std::path::PathBuf;
use std::time::SystemTime;
use zipped::Zipped;

pub use screen::OnScreen;

/// Rows that are drawn at once, or more if they are zipped, because it takes longer to get to them.
const STRIP: usize = 64;
const LONG_STRIP: usize = 256;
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
    pub fn new((left, top): Size, (width, height): Size) -> Self {
        let side = |at: u32| at.min(i32::MAX as u32) as i32;
        let (right, bottom) = (left.saturating_add(width), top.saturating_add(height));
        Area { left: side(left), top: side(top), right: side(right), bottom: side(bottom) }
    }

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
    Zipped {
        zipped: Zipped,
        differences: bool,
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

impl Layer {
    /// Where its pixels are. Groups have none.
    fn area(&self) -> Option<Area> {
        self.colours.first().map(|c| c.area)
    }

    fn channels(&self) -> impl Iterator<Item = &Channel> {
        self.colours.iter().chain(&self.alpha).chain(self.mask.as_ref().map(|m| &m.channel))
    }
}

#[derive(Debug)]
pub struct Layers {
    path: PathBuf,
    /// The size of the file and when it was changed.
    stamp: (u64, Option<SystemTime>),
    pub size: Size,
    /// Whether Photoshop saved the finished picture too.
    pub finished: bool,
    depth: usize,
    mode: u16,
    profile: Option<Vec<u8>>,
    pub layers: Vec<Layer>,
    /// The outermost layers, from the bottom to the top.
    pub roots: Vec<usize>,
}

/// Colours and how much they cover, for every pixel of an area.
#[derive(Clone)]
struct Pixels {
    area: Area,
    colours: Vec<[f32; 4]>,
    alpha: Vec<f32>,
}

impl Pixels {
    fn clear(area: Area) -> Self {
        Pixels { area, colours: vec![[0.0; 4]; area.pixels()], alpha: vec![0.0; area.pixels()] }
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
    /// The mask of a group or an adjustment.
    fn mask(&self, layer: usize, area: Area) -> Result<Option<Vec<f32>>>;
}

impl Layers {
    /// Whether the file is still the one that was opened.
    pub fn is_current(&self) -> bool {
        File::open(&self.path).and_then(|f| stamp(&f)).is_ok_and(|s| s == self.stamp)
    }

    fn full(&self) -> Result<Full<'_>> {
        let file = File::open(&self.path)?;
        ensure!(stamp(&file)? == self.stamp, "This file was changed by another program.");
        Ok(Full { all: self, file })
    }

    /// How the layers look in the file: how opaque each one is, and 0 if it is hidden.
    pub fn looks(&self) -> Vec<u8> {
        self.layers.iter().map(|l| if l.visible { l.opacity } else { 0 }).collect()
    }

    pub(super) fn whole(&self) -> Area {
        Area::new((0, 0), self.size)
    }

    /// Rows to read or draw at once, of something this wide.
    fn strip(&self, wide: usize) -> usize {
        match self.depth {
            16 => (zipped::PIECE / (wide.max(1) * 2)).clamp(STRIP, LONG_STRIP),
            _ => STRIP,
        }
    }

    /// Draws a part of the picture with every pixel.
    pub fn draw(&self, looks: &[u8], area: Area) -> Result<RgbaImage> {
        let area = area.overlap(&self.whole()).context("This is outside of the picture.")?;
        let full = self.full()?;
        self.unzip(&full, self.drawn(looks)?)?;
        Ok(self.converted(self.strips(&full, looks, area)?))
    }

    fn converted(&self, image: RgbaImage) -> RgbaImage {
        match &self.profile {
            Some(profile) => to_srgb(image.into(), profile).into_rgba8(),
            None => image,
        }
    }

    /// The layers that have a part in the picture, and the groups they are in.
    fn drawn(&self, looks: &[u8]) -> Result<Vec<usize>> {
        ensure!(looks.len() == self.layers.len(), "These are not the layers of this file.");
        let mut found = vec![];
        let mut open = self.roots.clone();
        while let Some(at) = open.pop() {
            if looks[at] > 0 && self.layers[at].what != What::Adjustment {
                found.push(at);
                open.extend(&self.layers[at].children);
            }
        }
        Ok(found)
    }

    /// Gets ready what can only be unpacked from the start. The strips would wait for each other otherwise.
    fn unzip(&self, full: &Full, layers: impl IntoIterator<Item = usize>) -> Result<()> {
        let channels = layers.into_iter().flat_map(|at| self.layers[at].channels());
        let zipped: Vec<_> = channels.filter(|c| matches!(c.rows, Rows::Zipped { .. })).collect();
        zipped.into_par_iter().try_for_each(|c| full.read(c, 0..0).map(drop))
    }

    fn strips(&self, source: &impl Source, looks: &[u8], area: Area) -> Result<RgbaImage> {
        let (wide, rows) = (area.width(), self.strip(area.width()));
        let mut out = room(area.pixels() * 4)?;
        out.par_chunks_mut(wide * 4 * rows).enumerate().try_for_each(|(at, out)| {
            let top = area.top + (at * rows) as i32;
            let strip = Area { top, bottom: (top + rows as i32).min(area.bottom), ..area };
            let mut canvas = Pixels::clear(strip);
            self.compose(source, looks, &self.roots, &mut canvas)?;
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
    fn compose(&self, source: &impl Source, looks: &[u8], list: &[usize], canvas: &mut Pixels) -> Result<()> {
        let mut rest = list;
        while let [at, above @ ..] = rest {
            // Layers that are clipped to this one come and go with it.
            let count = above.iter().take_while(|l| self.layers[**l].clipped).count();
            let clipped;
            (clipped, rest) = above.split_at(count);
            let (layer, look) = (&self.layers[*at], looks[*at]);
            if look == 0 {
                continue;
            }
            let opacity = look as f32 / 255.0;
            if layer.what == What::Adjustment {
                // What it does to the colours below is missing, but not the layers that are clipped to it.
                if clipped.iter().any(|c| looks[*c] > 0) {
                    let mask = source.mask(*at, canvas.area)?;
                    self.onto_all(source, looks, clipped, canvas, |at| opacity * mask.as_ref().map_or(1.0, |m| m[at]))?;
                }
                continue;
            }
            if layer.what == What::Group && layer.through {
                self.pass_through(source, looks, *at, opacity * layer.fill, canvas)?;
                if clipped.iter().any(|c| looks[*c] > 0) {
                    // The clipped layers show where the group would if it was drawn by itself.
                    let own = self.group(source, looks, *at, canvas.area)?;
                    let there = canvas.alpha.clone();
                    // What it adds to the picture, of all that is there now.
                    let much = |at: usize| (own.alpha[at] * opacity * layer.fill / there[at]).min(1.0);
                    self.onto_all(source, looks, clipped, canvas, much)?;
                }
                continue;
            }
            let own = if layer.what == What::Group {
                Some(self.group(source, looks, *at, canvas.area)?)
            } else {
                source.pixels(*at, canvas.area)?
            };
            let Some(mut own) = own else { continue };
            if layer.mixes_clipped && clipped.iter().any(|c| looks[*c] > 0) {
                // As if this layer was everywhere, and then only where it really is.
                let before = canvas.part(own.area);
                let mut all = before.clone();
                let everywhere = vec![1.0; own.alpha.len()];
                layer.blend.draw(canvas_rows(&mut all, own.area), &own.colours, &everywhere, own.area.width(), 1.0, layer.fill);
                self.compose_clipped(source, looks, clipped, &mut all)?;
                all.lessen(&before, |at| own.alpha[at] * opacity);
                canvas.replace(&all);
                continue;
            }
            if !clipped.is_empty() {
                // They change its colours, but not where it shows.
                let alpha = std::mem::replace(&mut own.alpha, vec![1.0; own.area.pixels()]);
                self.compose_clipped(source, looks, clipped, &mut own)?;
                own.alpha = alpha;
            }
            layer.blend.draw(canvas_rows(canvas, own.area), &own.colours, &own.alpha, own.area.width(), opacity, layer.fill);
        }
        Ok(())
    }

    /// Draws clipped layers wherever there is something already, `much` of them at each place.
    fn onto_all(
        &self,
        source: &impl Source,
        looks: &[u8],
        clipped: &[usize],
        canvas: &mut Pixels,
        much: impl Fn(usize) -> f32,
    ) -> Result<()> {
        let before = canvas.clone();
        canvas.alpha.fill(1.0);
        self.compose_clipped(source, looks, clipped, canvas)?;
        canvas.alpha.copy_from_slice(&before.alpha);
        canvas.lessen(&before, much);
        Ok(())
    }

    /// A group by itself, on nothing.
    fn group(&self, source: &impl Source, looks: &[u8], group: usize, area: Area) -> Result<Pixels> {
        let mut own = Pixels::clear(area);
        self.compose(source, looks, &self.layers[group].children, &mut own)?;
        if let Some(mask) = source.mask(group, area)? {
            own.alpha.iter_mut().zip(mask).for_each(|(a, m)| *a *= m);
        }
        Ok(own)
    }

    fn compose_clipped(&self, source: &impl Source, looks: &[u8], list: &[usize], onto: &mut Pixels) -> Result<()> {
        list.iter().try_for_each(|at| self.compose(source, looks, std::slice::from_ref(at), onto))
    }

    fn pass_through(&self, source: &impl Source, looks: &[u8], group: usize, opacity: f32, canvas: &mut Pixels) -> Result<()> {
        let children = &self.layers[group].children;
        let mask = source.mask(group, canvas.area)?;
        if mask.is_none() && opacity == 1.0 {
            return self.compose(source, looks, children, canvas);
        }
        let before = canvas.clone();
        self.compose(source, looks, children, canvas)?;
        canvas.lessen(&before, |at| opacity * mask.as_ref().map_or(1.0, |m| m[at]));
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
struct Full<'a> {
    all: &'a Layers,
    file: File,
}

impl Source for Full<'_> {
    fn pixels(&self, layer: usize, area: Area) -> Result<Option<Pixels>> {
        let layer = &self.all.layers[layer];
        let Some(part) = layer.area().and_then(|own| own.overlap(&area)) else { return Ok(None) };
        let mut own = Pixels::clear(part);
        for (which, channel) in layer.colours.iter().enumerate() {
            self.values(channel, part, |at, v| own.colours[at][which] = v)?;
        }
        match &layer.alpha {
            Some(channel) => self.values(channel, part, |at, v| own.alpha[at] = v)?,
            None => own.alpha.fill(1.0),
        }
        if let Some(mask) = self.mask_of(layer, part)? {
            own.alpha.iter_mut().zip(mask).for_each(|(a, m)| *a *= m);
        }
        Ok(Some(own))
    }

    fn mask(&self, layer: usize, area: Area) -> Result<Option<Vec<f32>>> {
        self.mask_of(&self.all.layers[layer], area)
    }
}

impl Full<'_> {
    fn read(&self, channel: &Channel, rows: Range<usize>) -> Result<Vec<u8>> {
        let wide = channel.area.width() * self.all.depth / 8;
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
            Rows::Zipped { zipped, differences } => {
                let read = |data: &mut [u8], at| read_at(&self.file, data, channel.start + at).context(CUT_SHORT);
                let mut out = zipped.read(rows.start * wide..rows.end * wide, wide * channel.area.height(), read)?;
                if *differences {
                    out.chunks_mut(wide.max(1)).for_each(|row| add_up(row, self.all.depth));
                }
                Ok(out)
            }
        }
    }

    /// Puts the values of a channel where they belong in an area. `put` gets the place and the value.
    fn values(&self, channel: &Channel, area: Area, mut put: impl FnMut(usize, f32)) -> Result<()> {
        let Some(part) = area.overlap(&channel.area) else { return Ok(()) };
        let first = (part.top - channel.area.top) as usize;
        let data = self.read(channel, first..first + part.height())?;
        let (bytes, wide) = (self.all.depth / 8, channel.area.width());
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

fn stamp(file: &File) -> std::io::Result<(u64, Option<SystemTime>)> {
    let about = file.metadata()?;
    Ok((about.len(), about.modified().ok()))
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
