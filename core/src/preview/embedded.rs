//! Previews that programs and cameras store inside their own files.

use super::decode::{within, Size};
use super::{finished, Picture, Source};
use anyhow::{bail, ensure, Context, Result};
use base64::prelude::{Engine, BASE64_STANDARD};
use image::metadata::Orientation;
use image::{DynamicImage, RgbaImage};
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

const NONE: &str = "There is no preview in this file.";
const MAX_PREVIEW: u64 = 200 << 20;

fn read_at(file: &mut (impl Read + Seek), at: u64, len: u64) -> Result<Vec<u8>> {
    ensure!(len <= MAX_PREVIEW, "The preview in this file is too large.");
    file.seek(SeekFrom::Start(at))?;
    let mut bytes = vec![];
    file.take(len).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 == len, "This file is cut short.");
    Ok(bytes)
}

/// Krita, OpenRaster, Sketch, Adobe XD, Figma and Procreate files are zip archives with a picture inside.
pub fn from_zip(path: &Path) -> Result<Picture> {
    let mut zip = zip::ZipArchive::new(BufReader::new(File::open(path)?)).context(NONE)?;
    for name in [
        "mergedimage.png",
        "previews/preview.png",
        "preview.png",
        "QuickLook/Thumbnail.png",
        "thumbnail.png",
        "Thumbnails/thumbnail.png",
    ] {
        if let Ok(entry) = zip.by_name(name) {
            let mut bytes = vec![];
            entry.take(MAX_PREVIEW).read_to_end(&mut bytes)?;
            return finished(bytes);
        }
    }
    bail!(NONE)
}

/// Clip Studio Paint keeps its preview in a small SQLite database at the end of the file.
pub fn clip_studio(path: &Path) -> Result<Picture> {
    let mut file = File::open(path)?;
    ensure!(read_at(&mut file, 0, 8)? == b"CSFCHUNK", "This is not a Clip Studio file.");
    let mut at = 24;
    loop {
        let head = read_at(&mut file, at, 16).context(NONE)?;
        let len = u64::from_be_bytes(head[8..].try_into()?);
        if &head[..8] == b"CHNKSQLi" {
            let bytes = read_at(&mut file, at + 16, len)?;
            let mut db = rusqlite::Connection::open_in_memory()?;
            db.deserialize_read_exact("main", bytes.as_slice(), bytes.len(), true)?;
            return finished(db.query_row("SELECT ImageData FROM CanvasPreview LIMIT 1", [], |r| r.get(0)).context(NONE)?);
        }
        at = at.checked_add(16 + len).context(NONE)?;
    }
}

/// InDesign describes each page in XML inside the file, with a JPEG written as text.
pub fn xmp(path: &Path) -> Result<Picture> {
    let len = path.metadata()?.len();
    let bytes = read_at(&mut File::open(path)?, 0, len.min(MAX_PREVIEW))?;
    let mut best: &[u8] = &[];
    let mut rest = bytes.as_slice();
    while let Some(start) = find(rest, b"<xmpGImg:image>") {
        rest = &rest[start + 15..];
        let end = find(rest, b"</xmpGImg:image>").context(NONE)?;
        if end > best.len() {
            best = &rest[..end];
        }
        rest = &rest[end..];
    }
    // XML writes the line breaks as "&#xA;".
    let text = String::from_utf8_lossy(best).replace("&#xA;", "").replace(char::is_whitespace, "");
    finished(BASE64_STANDARD.decode(text)?)
}

fn find(bytes: &[u8], wanted: &[u8]) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = bytes[from..].iter().position(|b| *b == wanted[0]) {
        if bytes[from + at..].starts_with(wanted) {
            return Some(from + at);
        }
        from += at + 1;
    }
    None
}

/// Blender stores a small uncompressed picture in a block called TEST near the start.
pub fn blender(path: &Path) -> Result<DynamicImage> {
    let mut file = BufReader::new(File::open(path)?);
    let head = read_at(&mut file, 0, 17)?;
    ensure!(head.starts_with(b"BLENDER"), NONE);
    // "BLENDER-v405" until version 4, "BLENDER17-01v0500" since version 5.
    let new = head[7].is_ascii_digit();
    let (mut at, block, little) = if new { (17, 32, true) } else { (12, if head[7] == b'-' { 24 } else { 20 }, head[8] == b'v') };
    let number = |b: &[u8]| {
        let b: [u8; 4] = b[..4].try_into().unwrap_or_default();
        if little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        }
    };
    for _ in 0..8 {
        let head = read_at(&mut file, at, block)?;
        let len = number(&head[if new { 16 } else { 4 }..]) as u64;
        if &head[..4] == b"TEST" {
            let data = read_at(&mut file, at + block, len)?;
            ensure!(data.len() >= 8, NONE);
            let (w, h) = (number(&data), number(&data[4..]));
            let size = (w as usize).checked_mul(h as usize).and_then(|n| n.checked_mul(4)).context(NONE)?;
            let pixels = data.get(8..8 + size).context(NONE)?.to_vec();
            return Ok(DynamicImage::from(RgbaImage::from_raw(w, h, pixels).context(NONE)?).flipv());
        }
        ensure!(&head[..4] == b"REND" || &head[..4] == b"GLOB", NONE);
        at += block + len;
    }
    bail!(NONE)
}

/// Every camera RAW format carries at least one finished JPEG. This finds the largest.
pub fn raw_photo(path: &Path) -> Result<Source> {
    let mut file = BufReader::new(File::open(path)?);
    let head = read_at(&mut file, 0, 92)?;
    let mut found = Previews::default();
    if head.starts_with(b"FUJIFILM") {
        let number = |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]) as u64;
        found.jpegs.push((number(84), number(88)));
    } else if &head[4..8] == b"ftyp" {
        let len = file.seek(SeekFrom::End(0))?;
        canon_boxes(&mut file, 0, len, &mut found, 0)?;
    } else {
        tiff(&mut file, &head, &mut found)?;
    }
    found.jpegs.sort_by_key(|(_, len)| std::cmp::Reverse(*len));
    for (at, len) in &found.jpegs {
        let Ok(bytes) = read_at(&mut file, *at, *len) else { continue };
        // Some RAW data is itself stored as lossless JPEG, which nothing but RAW software reads.
        if !bytes.starts_with(&[0xff, 0xd8]) || is_lossless(&bytes) {
            continue;
        }
        let turn = found.turn.filter(|t| *t != Orientation::NoTransforms && !has_exif(&bytes));
        let picture = finished(bytes)?;
        return Ok(match turn {
            None => Source::Packed(picture),
            Some(turn) => Source::Turned(picture, turn),
        });
    }
    bail!(NONE)
}

#[derive(Default)]
struct Previews {
    jpegs: Vec<(u64, u64)>,
    turn: Option<Orientation>,
}

/// Walks the directories of a TIFF-like file, which is what most cameras write.
fn tiff(file: &mut (impl Read + Seek), head: &[u8], found: &mut Previews) -> Result<()> {
    let little = match &head[..2] {
        b"II" => true,
        b"MM" => false,
        _ => bail!(NONE),
    };
    let u16_at = |b: &[u8], at: usize| if little { u16::from_le_bytes([b[at], b[at + 1]]) } else { u16::from_be_bytes([b[at], b[at + 1]]) } as u64;
    let u32_at = |b: &[u8], at: usize| {
        let b = [b[at], b[at + 1], b[at + 2], b[at + 3]];
        (if little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }) as u64
    };
    let mut todo = vec![u32_at(head, 4)];
    let mut seen = vec![];
    while let Some(at) = todo.pop() {
        if at == 0 || seen.contains(&at) || seen.len() > 32 {
            continue;
        }
        seen.push(at);
        let Ok(count) = read_at(file, at, 2) else { continue };
        let count = u16_at(&count, 0);
        let Ok(table) = read_at(file, at + 2, count * 12 + 4) else { continue };
        let (mut start, mut len, mut compression) = ((0, 0), (0, 0), 0);
        for entry in table[..count as usize * 12].as_chunks::<12>().0 {
            let (tag, kind, count) = (u16_at(entry, 0), u16_at(entry, 2), u32_at(entry, 4));
            let value = if kind == 3 { u16_at(entry, 8) } else { u32_at(entry, 8) };
            match tag {
                0x103 => compression = value,
                0x112 if found.turn.is_none() => found.turn = Orientation::from_exif(value as u8),
                0x111 if count == 1 => start.0 = value,
                0x117 if count == 1 => len.0 = value,
                0x201 => start.1 = value,
                0x202 => len.1 = value,
                // Panasonic stores the whole JPEG as the value of one tag.
                0x2e if kind == 7 => found.jpegs.push((value, count)),
                0x14a if count == 1 => todo.push(value),
                0x14a if count <= 16 => {
                    let list = read_at(file, value, count * 4)?;
                    todo.extend((0..count as usize).map(|i| u32_at(&list, i * 4)));
                }
                _ => {}
            }
        }
        if start.1 > 0 {
            found.jpegs.push((start.1, len.1));
        }
        if start.0 > 0 && (compression == 6 || compression == 7) {
            found.jpegs.push((start.0, len.0));
        }
        todo.push(u32_at(&table, count as usize * 12));
    }
    Ok(())
}

/// Canon CR3 is built like an MP4 file. Its previews sit in PRVW boxes and at the start of `mdat`.
fn canon_boxes(file: &mut (impl Read + Seek), mut at: u64, end: u64, found: &mut Previews, depth: u8) -> Result<()> {
    while at + 8 <= end {
        let head = read_at(file, at, 8)?;
        let mut len = u32::from_be_bytes(head[..4].try_into()?) as u64;
        let mut body = at + 8;
        if len == 1 {
            len = u64::from_be_bytes(read_at(file, body, 8)?.try_into().unwrap_or_default());
            body += 8;
        } else if len == 0 {
            len = end - at;
        }
        ensure!(len >= body - at, NONE);
        let next = at.checked_add(len).context(NONE)?.min(end);
        match &head[4..8] {
            b"moov" if depth < 4 => canon_boxes(file, body, next, found, depth + 1)?,
            // A box named by a 16 byte id. The preview one has 8 more bytes before its content.
            b"uuid" if depth < 4 => {
                let id = read_at(file, body, 4)?;
                let skip = if id == [0xea, 0xf4, 0x2b, 0x5e] { 24 } else { 16 };
                let _ = canon_boxes(file, body + skip, next, found, depth + 1);
            }
            b"CMT1" => {
                let mut part = Cursor::new(read_at(file, body, next - body)?);
                let head = part.get_ref().clone();
                if head.len() >= 8 {
                    let mut ignored = Previews::default();
                    let _ = tiff(&mut part, &head, &mut ignored);
                    found.turn = ignored.turn;
                }
            }
            b"PRVW" if next - body > 16 => {
                let head = read_at(file, body, 16)?;
                found.jpegs.push((body + 16, u32::from_be_bytes(head[12..16].try_into()?) as u64));
            }
            b"mdat" => {
                let len = jpeg_length(file, body, next)?;
                found.jpegs.extend(len.map(|len| (body, len)));
            }
            _ => {}
        }
        at = next;
    }
    Ok(())
}

/// Where the JPEG that starts here ends, or `None` if none does.
fn jpeg_length(file: &mut (impl Read + Seek), at: u64, end: u64) -> Result<Option<u64>> {
    let bytes = read_at(file, at, (end - at).min(64 << 20))?;
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return Ok(None);
    }
    // Inside the picture data 0xff is always followed by 0 or a restart mark, so this is the real end.
    let mut pos = 2;
    while pos + 4 <= bytes.len() && bytes[pos] == 0xff && bytes[pos + 1] != 0xda {
        pos += 2 + u16::from_be_bytes([bytes[pos + 2], bytes[pos + 3]]) as usize;
    }
    Ok(bytes.get(pos..).and_then(|b| find(b, &[0xff, 0xd9])).map(|n| (pos + n + 2) as u64))
}

/// The first segment of the JPEG with this marker and start, up to the picture data.
fn segment<'a>(bytes: &'a [u8], wanted: u8, start: &[u8]) -> Option<&'a [u8]> {
    let mut at = 2;
    while let Some([0xff, marker, a, b]) = bytes.get(at..at + 4) {
        let len = u16::from_be_bytes([*a, *b]) as usize;
        let data = bytes.get(at + 4..at + 2 + len).unwrap_or_default();
        if *marker == wanted && data.starts_with(start) {
            return Some(data);
        }
        if *marker == 0xda {
            return None;
        }
        at += 2 + len;
    }
    None
}

fn is_lossless(bytes: &[u8]) -> bool {
    segment(bytes, 0xc3, &[]).is_some()
}

fn has_exif(bytes: &[u8]) -> bool {
    segment(bytes, 0xe1, b"Exif").is_some()
}

/// The small picture most cameras and phones put at the start of a photo of this size.
pub fn photo_thumbnail(start: &[u8], whole: Size, turn: Orientation) -> Result<DynamicImage> {
    let exif = segment(start, 0xe1, b"Exif\0\0").and_then(|s| s.get(6..)).context(NONE)?;
    ensure!(exif.len() > 8, NONE);
    let mut found = Previews::default();
    tiff(&mut Cursor::new(exif), exif, &mut found)?;
    let (at, len) = found.jpegs.first().context(NONE)?;
    let small = image::load_from_memory(exif.get(*at as usize..(at + len) as usize).context(NONE)?)?;
    // Cameras fill up photos with other proportions with black bars.
    let (w, h) = within(whole, (small.width(), small.height()));
    let mut small = small.crop_imm((small.width() - w) / 2, (small.height() - h) / 2, w, h);
    small.apply_orientation(turn);
    Ok(small)
}
