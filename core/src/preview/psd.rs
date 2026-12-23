//! Photoshop files. Photoshop saves the finished picture inside them, so no layers need drawing.

use super::{encode, finished, Picture};
use anyhow::{bail, ensure, Context, Result};
use image::{DynamicImage, GrayImage, RgbImage, RgbaImage};
use rayon::prelude::*;
use std::fs;
use std::path::Path;

const THUMBNAIL: u16 = 1036;
const VERSION_INFO: u16 = 1057;
const MAX_PIXELS: usize = 600_000_000;

pub fn view(path: &Path) -> Result<Picture> {
    let bytes = fs::read(path)?;
    let file = Psd::parse(&bytes)?;
    match file.picture() {
        Ok(image) => encode(image),
        // Saved without "Maximize Compatibility", or in a colour mode that is not supported.
        Err(e) => file.thumbnail().map_err(|_| e),
    }
}

struct Psd<'a> {
    big: bool,
    channels: usize,
    height: usize,
    width: usize,
    depth: usize,
    mode: u16,
    palette: &'a [u8],
    resources: &'a [u8],
    /// The first extra channel is transparency, which a negative layer count says.
    transparent: bool,
    picture: &'a [u8],
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(n).context("This Photoshop file is cut short.")?;
        self.0 = tail;
        Ok(head)
    }

    fn number(&mut self, bytes: usize) -> Result<usize> {
        Ok(self.take(bytes)?.iter().fold(0, |n, b| n << 8 | *b as usize))
    }
}

impl<'a> Psd<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self> {
        let mut r = Reader(bytes);
        ensure!(r.take(4)? == b"8BPS", "This is not a Photoshop file.");
        let big = r.number(2)? == 2;
        r.take(6)?;
        let (channels, height, width) = (r.number(2)?, r.number(4)?, r.number(4)?);
        let (depth, mode) = (r.number(2)?, r.number(2)? as u16);
        let mut section = |size| r.number(size).and_then(|n| r.take(n));
        let size = if big { 8 } else { 4 };
        let (palette, resources, layers) = (section(4)?, section(4)?, section(size)?);
        let transparent = layers.get(size..size + 2).is_some_and(|n| n[0] & 0x80 != 0);
        ensure!(width > 0 && height > 0 && width.saturating_mul(height) <= MAX_PIXELS, "This picture is too large to show.");
        Ok(Psd { big, channels, height, width, depth, mode, palette, resources, transparent, picture: r.0 })
    }

    fn resource(&self, wanted: u16) -> Option<&'a [u8]> {
        let mut r = Reader(self.resources);
        while r.take(4).ok()? == b"8BIM" {
            let id = r.number(2).ok()?;
            let name = r.number(1).ok()?;
            r.take(name + (name + 1) % 2).ok()?;
            let size = r.number(4).ok()?;
            let data = r.take(size).ok()?;
            if id == wanted as usize {
                return Some(data);
            }
            r.take(size % 2).ok()?;
        }
        None
    }

    fn thumbnail(&self) -> Result<Picture> {
        let data = self.resource(THUMBNAIL).and_then(|d| d.get(28..)).context("no thumbnail")?;
        finished(data.to_vec())
    }

    fn picture(&self) -> Result<DynamicImage> {
        // Byte 4 says whether the finished picture is real or only a white placeholder.
        if self.resource(VERSION_INFO).and_then(|v| v.get(4)) == Some(&0) {
            bail!("This file was saved without a preview. In Photoshop, turn on Maximize Compatibility and save it again.");
        }
        let (w, h) = (self.width, self.height);
        let planes = self.planes()?;
        let at = |c: usize, i: usize| planes[c][i];
        let fill = |step: usize, pixel: &(dyn Fn(usize, &mut [u8]) + Sync)| {
            let mut out = vec![0; w * h * step];
            out.par_chunks_mut(step * w).enumerate().for_each(|(y, row)| {
                row.chunks_exact_mut(step).enumerate().for_each(|(x, p)| pixel(y * w + x, p));
            });
            out
        };
        let (wide, high) = (w as u32, h as u32);
        let rgb = |data| RgbImage::from_raw(wide, high, data).map(DynamicImage::from);
        match (self.mode, planes.len()) {
            (1 | 8, 1..) => GrayImage::from_raw(wide, high, planes[0].clone()).map(DynamicImage::from),
            (2, 1..) if self.palette.len() >= 768 => rgb(fill(3, &|i, p| {
                for (c, v) in p.iter_mut().enumerate() {
                    *v = self.palette[c * 256 + at(0, i) as usize];
                }
            })),
            (3, 4..) if self.transparent => RgbaImage::from_raw(
                wide,
                high,
                fill(4, &|i, p| {
                    // The colours are stored blended with white. Take the white out again.
                    let a = at(3, i);
                    for (c, out) in p[..3].iter_mut().enumerate() {
                        let v = at(c, i) as i32;
                        *out = if a == 0 { 0 } else { (255 - (255 - v) * 255 / a as i32).clamp(0, 255) as u8 };
                    }
                    p[3] = a;
                }),
            )
            .map(DynamicImage::from),
            (3, 3..) => rgb(fill(3, &|i, p| p.iter_mut().enumerate().for_each(|(c, v)| *v = at(c, i)))),
            // Ink is stored inverted, so this is the usual quick conversion.
            (4, 4..) => rgb(fill(3, &|i, p| {
                p.iter_mut().enumerate().for_each(|(c, v)| *v = (at(c, i) as u16 * at(3, i) as u16 / 255) as u8)
            })),
            _ => None,
        }
        .context("This Photoshop colour mode cannot be shown at full size.")
    }

    fn planes(&self) -> Result<Vec<Vec<u8>>> {
        ensure!(self.depth == 8 || self.depth == 16, "Only 8 and 16 bit Photoshop files can be shown at full size.");
        let bytes = self.depth / 8;
        let used = self.channels.min(match self.mode {
            1 | 2 | 8 => 1,
            _ => 4,
        });
        let row = self.width * bytes;
        let mut r = Reader(self.picture);
        let packed = match r.number(2)? {
            0 => false,
            1 => true,
            _ => bail!("This Photoshop compression is not supported."),
        };
        let rows: Vec<&[u8]> = if packed {
            let size = if self.big { 4 } else { 2 };
            let mut lengths = Reader(r.take(self.channels * self.height * size)?);
            (0..used * self.height).map(|_| r.take(lengths.number(size)?)).collect::<Result<_>>()?
        } else {
            (0..used * self.height).map(|_| r.take(row)).collect::<Result<_>>()?
        };
        Ok(rows
            .par_chunks(self.height)
            .map(|rows| {
                let (mut plane, mut line) = (Vec::with_capacity(self.width * self.height), Vec::with_capacity(row));
                for data in rows {
                    line.clear();
                    if packed {
                        unpack(data, &mut line)
                    } else {
                        line.extend_from_slice(data)
                    }
                    line.resize(row, 0);
                    // The high byte comes first, so 16 bit becomes 8 bit by skipping every other one.
                    plane.extend(line.iter().step_by(bytes));
                }
                plane
            })
            .collect())
    }
}

/// PackBits: a count byte, then either that many bytes as they are or one byte to repeat.
fn unpack(mut data: &[u8], out: &mut Vec<u8>) {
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
