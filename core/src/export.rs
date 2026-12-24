//! Writes what is seen of a file as a picture of its own.

use crate::preview::layers::{Area, Layers, Look};
use crate::preview::{self, within, Shrinking, Size, Whole};
use anyhow::{ensure, Context, Result};
use image::codecs::webp::WebPEncoder;
use image::{DynamicImage, ExtendedColorType, RgbaImage};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::Path;
use std::sync::{Condvar, Mutex};

/// Pixels of all pictures that are opened at the same time. Each one takes about ten bytes while it is written.
const TOGETHER: u64 = 100_000_000;
/// For pictures whose size is not known before they are opened.
const USUAL: u64 = 24_000_000;

/// Pixels that are drawn at once. More of them would only take more memory.
const PART: u32 = 8 << 20;

/// Lets small pictures be worked on together, and huge ones alone, so that they do not need too much memory.
#[derive(Default)]
pub struct Turns {
    taken: Mutex<u64>,
    given_back: Condvar,
}

/// Lasts until it is dropped.
pub struct Turn<'a> {
    turns: &'a Turns,
    pixels: u64,
}

impl Turns {
    /// Waits until there is memory for this picture, or until nothing else is open.
    pub fn wait_for(&self, picture: &Path) -> Turn<'_> {
        let pixels = preview::size(picture).map_or(USUAL, |(w, h)| w as u64 * h as u64);
        let taken = self.taken.lock().unwrap();
        *self.given_back.wait_while(taken, |taken| *taken > 0 && *taken + pixels > TOGETHER).unwrap() += pixels;
        Turn { turns: self, pixels }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        *self.turns.taken.lock().unwrap() -= self.pixels;
        self.turns.given_back.notify_all();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    /// Keeps everything, also what is transparent.
    Png,
    Jpg,
    /// Keeps everything too, and is smaller than a PNG.
    Webp,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpg => "jpg",
            Format::Webp => "webp",
        }
    }

    /// The format itself has no room for more.
    fn longest_side(self) -> u32 {
        match self {
            Format::Png => i32::MAX as u32,
            Format::Jpg => 65_535,
            Format::Webp => 16_383,
        }
    }
}

/// What is to be written, with every pixel it has.
#[derive(Clone, Copy)]
pub enum Seen<'a> {
    Picture(&'a Whole),
    /// Drawn from the layers of a Photoshop file.
    Layers(&'a Layers, &'a [Look]),
}

impl Seen<'_> {
    pub fn size(&self) -> Size {
        match self {
            Seen::Picture(whole) => whole.size(),
            Seen::Layers(layers, _) => layers.size,
        }
    }
}

/// The part of a picture that is wanted, and its size.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Cut {
    pub area: Option<Frame>,
    /// How many pixels the longer side gets. Only a drawing can get more than it has.
    pub longest: Option<u32>,
    /// How many it gets at most, also for a drawing.
    pub limit: Option<u32>,
}

/// An area, as it was chosen on a picture that was `of` this size.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Frame {
    pub at: Size,
    pub size: Size,
    pub of: Size,
}

impl Frame {
    /// The same area in the real picture. A drawing can have another size on screen than here.
    fn on(&self, (width, height): Size) -> Result<(Size, Size)> {
        let (x, y) = (width as f64 / self.of.0 as f64, height as f64 / self.of.1 as f64);
        // Small drawings can differ more, because their size is rounded in another way.
        let rounded = width.abs_diff(self.of.0) <= 1 && height.abs_diff(self.of.1) <= 1;
        ensure!(rounded || (x / y - 1.0).abs() < 0.01, "This picture was changed by another program in the meantime.");
        let along = |at: u32, size: u32, by: f64, all: u32| {
            let from = ((at as f64 * by).round() as u32).min(all - 1);
            (from, ((size as f64 * by).round() as u32).clamp(1, all - from))
        };
        let (left, wide) = along(self.at.0, self.size.0, x, width);
        let (top, high) = along(self.at.1, self.size.1, y, height);
        Ok(((left, top), (wide, high)))
    }
}

type Progress<'a> = &'a dyn Fn(u32, u32) -> Result<()>;

/// What is seen, cut out and in the size it will have.
pub struct View<'a> {
    seen: Seen<'a>,
    at: Size,
    area: Size,
    size: Size,
}

impl<'a> View<'a> {
    pub fn new(seen: Seen<'a>, cut: &Cut) -> Result<View<'a>> {
        let whole = seen.size();
        let (at, area) = cut.area.as_ref().map_or(Ok(((0, 0), whole)), |frame| frame.on(whole))?;
        let size = match (cut.longest, seen) {
            (None, _) => area,
            (Some(longest), Seen::Picture(Whole::Drawing(_))) => {
                let scale = longest as f64 / area.0.max(area.1) as f64;
                let side = |n: u32| ((n as f64 * scale).round() as u32).max(1);
                (side(area.0), side(area.1))
            }
            (Some(longest), _) => within(area, (longest, longest)),
        };
        let size = cut.limit.map_or(size, |limit| within(size, (limit, limit)));
        Ok(View { seen, at, area, size })
    }

    pub fn size(&self) -> Size {
        self.size
    }

    fn is_opaque(&self) -> bool {
        match self.seen {
            Seen::Picture(whole) => whole.is_opaque(),
            // It takes drawing them to know.
            Seen::Layers(..) => false,
        }
    }

    fn rows(&self, top: u32, count: u32) -> Result<RgbaImage> {
        let (left, top, width) = (self.at.0, self.at.1 + top, self.area.0);
        let count = count.min(self.at.1 + self.area.1 - top);
        match self.seen {
            Seen::Picture(whole) => whole.part((left, top), (width, count)),
            Seen::Layers(layers, looks) => {
                let [left, top, right, bottom] = [left, top, left + width, top + count].map(|side| side as i32);
                layers.draw(looks, Area { left, top, right, bottom })
            }
        }
    }

    /// Hands over the picture from the top to the bottom. `progress` gets the rows that are done and all of them, and
    /// can end it with an error.
    fn each(&self, progress: Progress, mut take: impl FnMut(RgbaImage) -> Result<()>) -> Result<()> {
        let (width, height) = self.area;
        if let (Seen::Picture(Whole::Drawing(drawing)), true) = (self.seen, self.size != self.area) {
            progress(0, height)?;
            let scale = self.size.0 as f64 / width as f64;
            let at = [self.at.0, self.at.1].map(|side| (side as f64 * scale).round() as u32);
            take(drawing.draw(scale as f32, (at[0], at[1]), self.size)?)?;
            return progress(height, height);
        }
        let count = (PART / width.max(1)).max(64);
        let mut shrinking = (self.size != self.area).then(|| Shrinking::new(self.size));
        for top in (0..height).step_by(count as usize) {
            progress(top, height)?;
            let rows = self.rows(top, count)?;
            match &mut shrinking {
                Some(shrinking) => shrinking.add(rows)?,
                None => take(rows)?,
            }
        }
        if let Some(shrinking) = shrinking {
            take(shrinking.finish()?)?;
        }
        progress(height, height)
    }

    /// All pixels at once.
    pub fn pixels(&self, progress: Progress) -> Result<RgbaImage> {
        let mut all = room(bytes(self.size, 4))?;
        self.each(progress, |rows| {
            all.extend_from_slice(&rows);
            Ok(())
        })?;
        RgbaImage::from_raw(self.size.0, self.size.1, all).context("This picture is too large.")
    }

    /// `quality` is up to 100, for a JPG.
    pub fn write(&self, format: Format, quality: u8, to: impl Write, progress: Progress) -> Result<()> {
        ensure!(
            self.size.0.max(self.size.1) <= format.longest_side(),
            "This picture is too large for this format. A PNG can hold it."
        );
        match format {
            Format::Png => self.png(to, progress),
            Format::Jpg => self.jpg(quality, to, progress),
            Format::Webp => self.webp(to, progress),
        }
    }

    fn png(&self, to: impl Write, progress: Progress) -> Result<()> {
        let opaque = self.is_opaque();
        let mut encoder = png::Encoder::new(to, self.size.0, self.size.1);
        encoder.set_color(if opaque { png::ColorType::Rgb } else { png::ColorType::Rgba });
        // A slower one takes ten times as long, for a file that is some 3% smaller.
        encoder.set_compression(png::Compression::Fast);
        encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
        let mut writer = encoder.write_header()?;
        let mut out = writer.stream_writer()?;
        self.each(progress, |rows| {
            if opaque {
                out.write_all(&DynamicImage::from(rows).into_rgb8())?;
            } else {
                out.write_all(&rows)?;
            }
            Ok(())
        })?;
        out.finish()?;
        writer.finish()?;
        Ok(())
    }

    /// What is transparent becomes white, because this kind of file cannot have it.
    fn jpg(&self, quality: u8, to: impl Write, progress: Progress) -> Result<()> {
        let mut all = room(bytes(self.size, 3))?;
        self.each(progress, |rows| {
            let on_white = |c: u8, alpha: u8| ((c as u32 * alpha as u32 + 255 * (255 - alpha as u32) + 127) / 255) as u8;
            all.extend(rows.pixels().flat_map(|p| [0, 1, 2].map(|c| on_white(p[c], p[3]))));
            Ok(())
        })?;
        let mut encoder = Encoder::new(to, quality.clamp(1, 100));
        // Otherwise, coloured edges would get blurred.
        encoder.set_sampling_factor(SamplingFactor::R_4_4_4);
        encoder.encode(&all, self.size.0 as u16, self.size.1 as u16, ColorType::Rgb)?;
        Ok(())
    }

    fn webp(&self, to: impl Write, progress: Progress) -> Result<()> {
        let all = self.pixels(progress)?;
        let encoder = WebPEncoder::new_lossless(to);
        if self.is_opaque() {
            let all = DynamicImage::from(all).into_rgb8();
            encoder.encode(&all, self.size.0, self.size.1, ExtendedColorType::Rgb8)?;
        } else {
            encoder.encode(&all, self.size.0, self.size.1, ExtendedColorType::Rgba8)?;
        }
        Ok(())
    }
}

fn bytes(size: Size, channels: usize) -> usize {
    size.0 as usize * size.1 as usize * channels
}

/// An ordinary allocation that fails would end the app.
fn room(bytes: usize) -> Result<Vec<u8>> {
    let mut all = vec![];
    all.try_reserve_exact(bytes).ok().context("There is not enough memory for this picture.")?;
    Ok(all)
}
