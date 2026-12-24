//! Photoshop files. Photoshop usually saves the finished picture inside them, so no layers need drawing.

use super::decode::{room, Open, Size};
use super::layers::Layers;
use super::{finished, Picture, Source};
use anyhow::{bail, ensure, Context, Result};
use image::{DynamicImage, GrayImage, RgbImage, RgbaImage};
use rayon::prelude::*;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

const THUMBNAIL: u16 = 1036;
const COLOUR_PROFILE: u16 = 1039;
const VERSION_INFO: u16 = 1057;
const MAX_PIXELS: usize = 600_000_000;
pub const CUT_SHORT: &str = "This Photoshop file is cut short.";

pub fn view(path: &Path) -> Result<Source> {
    let mut file = Psd::open(path)?;
    match file.picture() {
        Ok(image) => Ok(Source::Open(Open { profile: file.head.profile(), ..image.into() })),
        // Saved without "Maximize Compatibility", or in a colour mode that is not supported.
        Err(e) => match Layers::open(path) {
            Ok(layers) => Ok(Source::Layers(layers)),
            Err(_) => file.head.thumbnail().map(Source::Packed).map_err(|_| e),
        },
    }
}

/// Reads only the start of the file.
pub fn size(start: &[u8]) -> Option<Size> {
    let side = |at: usize| start.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes);
    let found = Some((side(18)?, side(14)?));
    found.filter(|(w, h)| start.starts_with(b"8BPS") && *w > 0 && *h > 0)
}

/// The small picture near the start of the file.
pub fn thumbnail(path: &Path) -> Result<Picture> {
    Head::read(&mut BufReader::new(File::open(path)?))?.thumbnail()
}

/// The same, if there is no finished picture.
pub fn stand_in(path: &Path) -> Option<Picture> {
    let head = Head::read(&mut BufReader::new(File::open(path).ok()?)).ok()?;
    head.thumbnail().ok().filter(|_| !head.is_finished())
}

/// What comes before the layers.
pub struct Head {
    /// Some numbers take more bytes in a PSB.
    pub big: bool,
    pub channels: usize,
    pub height: usize,
    pub width: usize,
    pub depth: usize,
    pub mode: u16,
    palette: Vec<u8>,
    resources: Vec<u8>,
}

struct Psd {
    head: Head,
    /// Stands where the finished picture starts, after the layers. They can take gigabytes and are never read.
    file: BufReader<File>,
    /// The first extra channel is transparency, which a negative layer count says.
    transparent: bool,
}

pub fn number(from: &mut impl Read, bytes: usize) -> Result<usize> {
    let mut buffer = [0; 8];
    from.read_exact(&mut buffer[8 - bytes..]).context(CUT_SHORT)?;
    Ok(u64::from_be_bytes(buffer) as usize)
}

pub fn take(from: &mut impl Read, len: usize) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    from.take(len as u64).read_to_end(&mut bytes)?;
    ensure!(bytes.len() == len, CUT_SHORT);
    Ok(bytes)
}

fn find_resource(mut rest: &[u8], wanted: u16) -> Option<&[u8]> {
    while let Some((head, tail)) = rest.split_at_checked(7).filter(|(head, _)| head.starts_with(b"8BIM")) {
        let id = u16::from_be_bytes([head[4], head[5]]);
        // The name and its length together take an even number of bytes, like the content after it.
        let tail = tail.get((head[6] as usize) | 1..)?;
        let (size, tail) = tail.split_first_chunk().map(|(n, tail)| (u32::from_be_bytes(*n) as usize, tail))?;
        let data = tail.get(..size)?;
        if id == wanted {
            return Some(data);
        }
        rest = tail.get(size + size % 2..)?;
    }
    None
}

impl Head {
    pub fn read(r: &mut BufReader<File>) -> Result<Self> {
        ensure!(take(r, 4)? == b"8BPS", "This is not a Photoshop file.");
        let big = number(r, 2)? == 2;
        take(r, 6)?;
        let (channels, height, width) = (number(r, 2)?, number(r, 4)?, number(r, 4)?);
        let (depth, mode) = (number(r, 2)?, number(r, 2)? as u16);
        ensure!(width > 0 && height > 0 && width.saturating_mul(height) <= MAX_PIXELS, "This picture is too large to show.");
        let mut section = || number(r, 4).and_then(|len| take(r, len));
        let (palette, resources) = (section()?, section()?);
        Ok(Head { big, channels, height, width, depth, mode, palette, resources })
    }

    /// Whether the finished picture is real or only a white placeholder.
    pub fn is_finished(&self) -> bool {
        self.resource(VERSION_INFO).and_then(|v| v.get(4)) != Some(&0)
    }

    pub fn profile(&self) -> Option<Vec<u8>> {
        self.resource(COLOUR_PROFILE).filter(|_| self.mode == 3).map(<[u8]>::to_vec)
    }

    fn resource(&self, wanted: u16) -> Option<&[u8]> {
        find_resource(&self.resources, wanted)
    }

    fn thumbnail(&self) -> Result<Picture> {
        let data = self.resource(THUMBNAIL).and_then(|d| d.get(28..)).context("no thumbnail")?;
        finished(data.to_vec())
    }
}

impl Psd {
    fn open(path: &Path) -> Result<Self> {
        let mut file = BufReader::new(File::open(path)?);
        let r = &mut file;
        let head = Head::read(r)?;
        let size = if head.big { 8 } else { 4 };
        let layers = number(r, size)? as u64;
        let start = r.stream_position()?;
        let transparent = layers >= size as u64 + 2 && {
            number(r, size)?;
            number(r, 2)? & 0x8000 != 0
        };
        r.seek(SeekFrom::Start(start.checked_add(layers).context(CUT_SHORT)?))?;
        Ok(Psd { head, file, transparent })
    }

    fn picture(&mut self) -> Result<DynamicImage> {
        if !self.head.is_finished() {
            bail!("This file was saved without a preview. In Photoshop, turn on Maximize Compatibility and save it again.");
        }
        let Head { width, height, depth, mode, channels, .. } = self.head;
        ensure!(depth == 8 || depth == 16, "Only 8 and 16 bit Photoshop files can be shown at full size.");
        let (wide, high) = (width as u32, height as u32);
        let transparent = self.transparent;
        let palette = std::mem::take(&mut self.head.palette);
        let rgb = |data| RgbImage::from_raw(wide, high, data).map(DynamicImage::from);
        match (mode, channels) {
            (1 | 8, 1..) => GrayImage::from_raw(wide, high, self.pixels::<1, 1>(|gray| gray)?).map(DynamicImage::from),
            (2, 1..) if palette.len() >= 768 => {
                rgb(self.pixels::<1, 3>(|[at]| [0, 256, 512].map(|colour| palette[colour + at as usize]))?)
            }
            (3, 4..) if transparent => {
                // The colours are stored blended with white. Take the white out again.
                let clear = |v: u8, a: u8| (255 - (255 - v as i32) * 255 / a as i32).clamp(0, 255) as u8;
                let data = self.pixels::<4, 4>(|[r, g, b, a]| match a {
                    0 => [0; 4],
                    a => [clear(r, a), clear(g, a), clear(b, a), a],
                })?;
                RgbaImage::from_raw(wide, high, data).map(DynamicImage::from)
            }
            (3, 3..) => rgb(self.pixels::<3, 3>(|colours| colours)?),
            // Ink is stored inverted, so this is the usual quick conversion.
            (4, 4..) => rgb(self.pixels::<4, 3>(|[c, m, y, k]| [c, m, y].map(|ink| (ink as u16 * k as u16 / 255) as u8))?),
            _ => None,
        }
        .context("This Photoshop colour mode cannot be shown at full size.")
    }

    /// Reads the first channels, which are stored one after another, and turns them into pixels.
    fn pixels<const FROM: usize, const TO: usize>(&mut self, convert: impl Fn([u8; FROM]) -> [u8; TO] + Sync) -> Result<Vec<u8>> {
        let (w, h, bytes) = (self.head.width, self.head.height, self.head.depth / 8);
        let packed = match number(&mut self.file, 2)? {
            0 => false,
            1 => true,
            _ => bail!("This Photoshop compression is not supported."),
        };
        // Where each row ends. Every row of every channel has a length of its own when it is packed.
        let mut ends = Vec::with_capacity(FROM * h);
        if packed {
            let size = if self.head.big { 4 } else { 2 };
            let lengths = take(&mut self.file, self.head.channels * h * size)?;
            let mut end = 0;
            ends.extend(lengths.chunks_exact(size).take(FROM * h).map(|n| {
                end += n.iter().fold(0, |n, b| n << 8 | *b as usize);
                end
            }));
        } else {
            ends.extend((1..=FROM * h).map(|row| row * w * bytes));
        }
        let data = take(&mut self.file, ends.last().copied().unwrap_or(0))?;
        let row = |at: usize| &data[if at == 0 { 0 } else { ends[at - 1] }..ends[at]];

        let mut out = room(w * h * TO)?;
        out.par_chunks_mut(w * TO).enumerate().for_each_init(
            || std::array::from_fn::<Vec<u8>, FROM, _>(|_| Vec::with_capacity(w * bytes)),
            |lines, (y, out)| {
                for (channel, line) in lines.iter_mut().enumerate() {
                    line.clear();
                    if packed {
                        unpack(row(channel * h + y), line);
                    } else {
                        line.extend_from_slice(row(channel * h + y));
                    }
                    line.resize(w * bytes, 0);
                }
                for (x, pixel) in out.as_chunks_mut::<TO>().0.iter_mut().enumerate() {
                    // The high byte comes first, so 16 bit becomes 8 bit by skipping every other one.
                    *pixel = convert(std::array::from_fn(|channel| lines[channel][x * bytes]));
                }
            },
        );
        Ok(out)
    }
}

/// PackBits: a count byte, then either that many bytes as they are or one byte to repeat.
pub fn unpack(mut data: &[u8], out: &mut Vec<u8>) {
    while let [n, rest @ ..] = data {
        data = rest;
        match *n as i8 {
            -128 => {}
            n if n >= 0 => {
                let (raw, rest) = data.split_at(data.len().min(n as usize + 1));
                out.extend_from_slice(raw);
                data = rest;
            }
            n => {
                if let [v, rest @ ..] = data {
                    out.extend(std::iter::repeat_n(*v, (1 - n as isize) as usize));
                    data = rest;
                }
            }
        }
    }
}
