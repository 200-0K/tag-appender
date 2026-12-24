//! Finds the layers in a Photoshop file. Their pixels are only read when they are needed.

use super::blend::Blend;
use super::zipped::Zipped;
use super::{stamp, Area, Channel, Layer, Layers, Mask, Rows, What, DEEPEST};
use crate::preview::psd::{find_resource, is_finished, number, take, COLOUR_PROFILE, CUT_SHORT, MAX_PIXELS};
use anyhow::{bail, ensure, Context, Result};
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

impl Layers {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        let stamp = stamp(&file)?;
        let r = &mut BufReader::new(file);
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
        let size = (width as u32, height as u32);
        let finished = is_finished(&resources);
        Ok(Layers { path: path.to_owned(), stamp, size, finished, depth, mode, profile, layers, roots })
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
        b"lfx2" | b"lmfx" | b"lfxs" => extra.inexact = effects(block).or(extra.inexact),
        b"knko" if block.first().is_some_and(|v| *v != 0) => extra.inexact = Some("Knockout"),
        _ => {}
    }
}

/// The effect of a layer, or `Effects` if there are several. They are switched on one by one, and all together with
/// `masterFXSwitch`.
fn effects(block: &[u8]) -> Option<&'static str> {
    let switch = |from: usize, key: &[u8]| {
        let at = from + block[from..].windows(key.len()).position(|w| w == key)?;
        let value = &block[at + key.len()..];
        Some((at, value.starts_with(b"bool").then(|| value.get(4) == Some(&1))))
    };
    if switch(0, b"masterFXSwitch").is_some_and(|(_, on)| on == Some(false)) {
        return None;
    }
    let mut found = None;
    let mut from = 0;
    while let Some((at, on)) = switch(from, b"enab") {
        from = at + 4;
        if on != Some(true) {
            continue;
        }
        // Before it are the last letters of the kind of effect, and two numbers.
        let effect = match at.checked_sub(12).map(|start| &block[start..start + 4]) {
            Some(b"DrSh") => "Shadow",
            Some(b"IrSh") => "Inner shadow",
            Some(b"OrGl" | b"IrGl") => "Glow",
            Some(b"ebbl") => "Bevel",
            Some(b"ChFX") => "Satin",
            Some(b"FrFX") => "Stroke",
            Some(b"SoFi") => "Colour overlay",
            Some(b"GrFl") => "Gradient overlay",
            Some(b"Fill") => "Pattern overlay",
            _ => "Effects",
        };
        found = Some(if found.is_none_or(|f| f == effect) { effect } else { "Effects" });
    }
    found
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
        how @ (2 | 3) => Rows::Zipped { zipped: Zipped::new(len.saturating_sub(2)), differences: how == 3 },
        _ => bail!("This Photoshop compression is not supported."),
    };
    Ok(Channel { area, start: r.stream_position()?, rows })
}
