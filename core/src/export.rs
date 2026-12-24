//! Writes what is seen of a file as a picture of its own.

use crate::preview::layers::{Area, Layers, Look};
use crate::preview::Whole;
use anyhow::{ensure, Context, Result};
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, ExtendedColorType, RgbaImage};
use serde::Deserialize;
use std::io::Write;

/// Pixels that are drawn at once. More of them would only take more memory.
const PART: u32 = 8 << 20;
const JPG_QUALITY: u8 = 92;
const LONGEST_JPG_SIDE: u32 = 65_535;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    /// Keeps everything, also what is transparent.
    Png,
    Jpg,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpg => "jpg",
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
    pub fn size(&self) -> (u32, u32) {
        match self {
            Seen::Picture(whole) => whole.size(),
            Seen::Layers(layers, _) => layers.size,
        }
    }

    fn is_opaque(&self) -> bool {
        match self {
            Seen::Picture(whole) => whole.is_opaque(),
            // It takes drawing them to know.
            Seen::Layers(..) => false,
        }
    }

    fn rows(&self, top: u32, count: u32) -> Result<RgbaImage> {
        let (width, height) = self.size();
        match self {
            Seen::Picture(whole) => whole.part((0, top), (width, count)),
            Seen::Layers(layers, looks) => {
                let bottom = top.saturating_add(count).min(height);
                layers.draw(looks, Area { left: 0, top: top as i32, right: width as i32, bottom: bottom as i32 })
            }
        }
    }

    /// Hands over the picture from the top to the bottom. `progress` gets the rows that are done and all of them, and
    /// can end it with an error.
    fn each(&self, progress: &dyn Fn(u32, u32) -> Result<()>, mut take: impl FnMut(RgbaImage) -> Result<()>) -> Result<()> {
        let (width, height) = self.size();
        let count = (PART / width.max(1)).max(64);
        for top in (0..height).step_by(count as usize) {
            progress(top, height)?;
            take(self.rows(top, count)?)?;
        }
        progress(height, height)
    }

    /// All pixels at once.
    pub fn pixels(&self, progress: &dyn Fn(u32, u32) -> Result<()>) -> Result<RgbaImage> {
        let (width, height) = self.size();
        let mut all = room(width as usize * height as usize * 4)?;
        self.each(progress, |rows| {
            all.extend_from_slice(&rows);
            Ok(())
        })?;
        RgbaImage::from_raw(width, height, all).context("This picture is too large.")
    }

    pub fn write(&self, format: Format, to: impl Write, progress: &dyn Fn(u32, u32) -> Result<()>) -> Result<()> {
        match format {
            Format::Png => self.png(to, progress),
            Format::Jpg => self.jpg(to, progress),
        }
    }

    fn png(&self, to: impl Write, progress: &dyn Fn(u32, u32) -> Result<()>) -> Result<()> {
        let ((width, height), opaque) = (self.size(), self.is_opaque());
        let mut encoder = png::Encoder::new(to, width, height);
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
    fn jpg(&self, to: impl Write, progress: &dyn Fn(u32, u32) -> Result<()>) -> Result<()> {
        let (width, height) = self.size();
        ensure!(width.max(height) <= LONGEST_JPG_SIDE, "This picture is too large for a JPG. A PNG can hold it.");
        let mut all = room(width as usize * height as usize * 3)?;
        self.each(progress, |rows| {
            let on_white = |c: u8, alpha: u8| ((c as u32 * alpha as u32 + 255 * (255 - alpha as u32) + 127) / 255) as u8;
            all.extend(rows.pixels().flat_map(|p| [0, 1, 2].map(|c| on_white(p[c], p[3]))));
            Ok(())
        })?;
        JpegEncoder::new_with_quality(to, JPG_QUALITY).encode(&all, width, height, ExtendedColorType::Rgb8)?;
        Ok(())
    }
}

/// An ordinary allocation that fails would end the app.
fn room(bytes: usize) -> Result<Vec<u8>> {
    let mut all = vec![];
    all.try_reserve_exact(bytes).ok().context("There is not enough memory for this picture.")?;
    Ok(all)
}
