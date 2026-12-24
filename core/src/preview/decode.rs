//! Turns pictures into pixels in the size they are shown in, as fast as the format allows.

use anyhow::{ensure, Context, Result};
use fast_image_resize::{MulDiv, ResizeOptions, Resizer};
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::Orientation;
use image::{DynamicImage, GrayImage, ImageBuffer, ImageDecoder, ImageFormat, ImageReader, Limits, RgbImage, RgbaImage};
use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
use rayon::prelude::*;
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor, Seek};
use std::path::Path;
use std::sync::Once;
use tiff::tags::Tag;
use tiff::ColorType;

pub type Size = (u32, u32);

const MAX_PIXELS: u64 = 600_000_000;

/// Room for pixels. An ordinary allocation that fails would end the app, and damaged files can claim any size.
pub fn room(bytes: usize) -> Result<Vec<u8>> {
    bytemuck::allocation::try_zeroed_vec(bytes).ok().context("There is not enough memory for this picture.")
}

pub fn check_size((w, h): Size) -> Result<()> {
    ensure!(w > 0 && h > 0 && w as u64 * h as u64 <= MAX_PIXELS, "This picture is too large to show.");
    Ok(())
}

/// A decoded picture. It may already be smaller than the one in the file.
pub struct Open {
    pub image: DynamicImage,
    /// The size of the picture in the file, before it is turned.
    pub whole: Size,
    pub profile: Option<Vec<u8>>,
    pub turn: Orientation,
}

impl From<DynamicImage> for Open {
    fn from(image: DynamicImage) -> Self {
        Open { whole: (image.width(), image.height()), image, profile: None, turn: Orientation::NoTransforms }
    }
}

impl Open {
    /// The size it is seen in.
    pub fn size(&self) -> Size {
        swapped(self.whole, self.turn)
    }

    pub fn is_opaque(&self) -> bool {
        use image::DynamicImage::*;
        match &self.image {
            ImageRgba8(all) => all.par_chunks(4 << 16).all(|part| part.as_chunks::<4>().0.iter().all(|p| p[3] == 255)),
            other => !other.color().has_alpha(),
        }
    }

    /// The picture as it is meant to be seen, no larger than `limit`, and the size of the whole one.
    /// Shrinking comes first, because everything after it is then quick.
    pub fn finish(self, limit: Option<Size>) -> (DynamicImage, Size) {
        let turned = self.turn;
        let limit = limit.map(|l| within(self.whole, swapped(l, turned)));
        let mut image = match limit {
            Some(size) if size.0 < self.image.width() => shrink(self.image, size),
            _ => self.image,
        };
        if let Some(profile) = &self.profile {
            image = to_srgb(image, profile);
        }
        image.apply_orientation(turned);
        (image, swapped(self.whole, turned))
    }

    /// The same for a part of a picture that was opened without a limit.
    pub fn part(&self, (x, y): Size, (width, height): Size) -> Result<DynamicImage> {
        let ((w, h), seen) = (self.whole, swapped(self.whole, self.turn));
        ensure!(x < seen.0 && y < seen.1 && width > 0 && height > 0, "This is outside of the picture.");
        let last = (x.saturating_add(width).min(seen.0) - 1, y.saturating_add(height).min(seen.1) - 1);
        // Where a pixel is in the file.
        let origin = |(x, y): Size| match self.turn {
            Orientation::NoTransforms => (x, y),
            Orientation::Rotate90 => (y, h - 1 - x),
            Orientation::Rotate180 => (w - 1 - x, h - 1 - y),
            Orientation::Rotate270 => (w - 1 - y, x),
            Orientation::FlipHorizontal => (w - 1 - x, y),
            Orientation::FlipVertical => (x, h - 1 - y),
            Orientation::Rotate90FlipH => (y, x),
            Orientation::Rotate270FlipH => (w - 1 - y, h - 1 - x),
        };
        let (a, b) = (origin((x, y)), origin(last));
        let image = self.image.crop_imm(a.0.min(b.0), a.1.min(b.1), a.0.abs_diff(b.0) + 1, a.1.abs_diff(b.1) + 1);
        let part = Open { profile: self.profile.clone(), turn: self.turn, ..image.into() };
        Ok(part.finish(None).0)
    }
}

fn swapped((w, h): Size, turn: Orientation) -> Size {
    match turn {
        Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH => (h, w),
        _ => (w, h),
    }
}

/// The largest size with the same proportions that fits.
pub fn within((w, h): Size, (most_w, most_h): Size) -> Size {
    let scale = (most_w as f64 / w as f64).min(most_h as f64 / h as f64).min(1.0);
    let side = |n: u32| ((n as f64 * scale).round() as u32).max(1);
    (side(w), side(h))
}

/// Whether a picture has far more pixels than the screen. Otherwise shrinking it would save nothing.
pub fn is_large(whole: Size, screen: Size) -> bool {
    let pixels = |(w, h): Size| w as u64 * h as u64;
    pixels(whole) > 2 * pixels(within(whole, screen))
}

pub fn shrink(image: DynamicImage, (w, h): Size) -> DynamicImage {
    let mut small = DynamicImage::new(w, h, image.color());
    match Resizer::new().resize(&image, &mut small, None) {
        Ok(()) => small,
        Err(_) => image.thumbnail_exact(w, h),
    }
}

/// Shrinks a picture that comes in parts, from the top to the bottom. Each part gets narrower at once, so that not all
/// of it has to be kept. The result looks the same as that of shrinking it as a whole.
pub struct Shrinking {
    size: Size,
    narrow: Vec<u8>,
}

impl Shrinking {
    pub fn new(size: Size) -> Self {
        Shrinking { size, narrow: vec![] }
    }

    pub fn add(&mut self, rows: RgbaImage) -> Result<()> {
        // Transparency is taken into account at the start and at the end. Doing so for each part would lose some.
        let mut rows = DynamicImage::from(rows);
        MulDiv::new().multiply_alpha_inplace(&mut rows)?;
        let narrow = resized(&rows, (self.size.0, rows.height()))?;
        self.narrow.try_reserve(narrow.len()).ok().context("There is not enough memory for this picture.")?;
        self.narrow.extend_from_slice(&narrow);
        Ok(())
    }

    pub fn finish(self) -> Result<RgbaImage> {
        let height = self.narrow.len() / 4 / self.size.0 as usize;
        let narrow = RgbaImage::from_raw(self.size.0, height as u32, self.narrow).context("This picture is too large.")?;
        let mut small = DynamicImage::from(resized(&narrow.into(), self.size)?);
        MulDiv::new().divide_alpha_inplace(&mut small)?;
        Ok(small.into_rgba8())
    }
}

fn resized(image: &DynamicImage, (width, height): Size) -> Result<RgbaImage> {
    let pixels = room(width as usize * height as usize * 4)?;
    let mut small = DynamicImage::from(RgbaImage::from_raw(width, height, pixels).context("This picture is too large.")?);
    Resizer::new().resize(image, &mut small, &ResizeOptions::new().use_alpha(false))?;
    Ok(small.into_rgba8())
}

/// Screens are treated as sRGB, so colours described in another way are converted.
pub fn to_srgb(image: DynamicImage, profile: &[u8]) -> DynamicImage {
    let transform = ColorProfile::new_from_slice(profile).ok().filter(|p| p.color_space == DataColorSpace::Rgb).and_then(|p| {
        p.create_transform_8bit(Layout::Rgba, &ColorProfile::new_srgb(), Layout::Rgba, TransformOptions::default()).ok()
    });
    let Some(transform) = transform else { return image };
    let source = image.into_rgba8();
    let mut result = RgbaImage::new(source.width(), source.height());
    let part = (source.width() as usize * 4 * 64).max(4);
    let done = result.par_chunks_mut(part).zip(source.par_chunks(part)).all(|(to, from)| transform.transform(from, to).is_ok());
    DynamicImage::from(if done { result } else { source })
}

/// The format of a picture that moves, and nothing for others. Reads no more of the file than this takes.
pub fn animation(path: &Path) -> Result<Option<ImageFormat>> {
    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let Some(format) = reader.format() else { return Ok(None) };
    let moves = match format {
        ImageFormat::Gif => true,
        ImageFormat::Png => PngDecoder::new(reader.into_inner()).and_then(|d| d.is_apng()).unwrap_or(false),
        ImageFormat::WebP => WebPDecoder::new(reader.into_inner()).is_ok_and(|d| d.has_animation()),
        _ => false,
    };
    Ok(moves.then_some(format))
}

/// The first picture of an animation. The rest of the file, which can be huge, is not read.
pub fn first(path: &Path) -> Result<Open> {
    open_with(ImageReader::open(path)?.with_guessed_format()?)
}

/// A picture file of a common kind, looked at but not decoded yet.
pub struct Packed<'a> {
    bytes: &'a [u8],
    format: ImageFormat,
    /// Before it is turned.
    pub whole: Size,
    profile: Option<Vec<u8>>,
    pub turn: Orientation,
}

impl<'a> Packed<'a> {
    /// Fails for formats that only the web view knows.
    pub fn new(bytes: &'a [u8]) -> Result<Self> {
        let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
        let format = reader.format().context("This is not a picture.")?;
        let mut decoder = reader.into_decoder()?;
        check_size(decoder.dimensions())?;
        Ok(Packed {
            bytes,
            format,
            whole: decoder.dimensions(),
            profile: decoder.icc_profile().ok().flatten(),
            turn: decoder.orientation().unwrap_or(Orientation::NoTransforms),
        })
    }

    /// The size it is seen in.
    pub fn size(&self) -> Size {
        swapped(self.whole, self.turn)
    }

    /// `turn` is for pictures whose direction is written somewhere else.
    pub fn open(self, limit: Option<Size>, turn: Orientation) -> Result<Open> {
        let turn = if self.turn == Orientation::NoTransforms { turn } else { self.turn };
        let size = limit.map(|l| within(self.whole, swapped(l, turn)));
        let image = match size {
            Some(size) if self.format == ImageFormat::Jpeg => jpeg(self.bytes, size).or_else(|_| read(self.bytes))?,
            _ => read(self.bytes)?,
        };
        Ok(Open { image, whole: self.whole, profile: self.profile, turn })
    }
}

fn read(bytes: &[u8]) -> Result<DynamicImage> {
    Ok(open_with(ImageReader::new(Cursor::new(bytes)).with_guessed_format()?)?.image)
}

/// JPEG can be decoded at a half, a quarter or an eighth of its size, which takes far less memory and time.
fn jpeg(bytes: &[u8], (w, h): Size) -> Result<DynamicImage> {
    use jpeg_decoder::{Decoder, PixelFormat};
    let mut decoder = Decoder::new(bytes);
    decoder.read_info()?;
    let info = decoder.info().context("This file cannot be read.")?;
    // What a progressive file takes, with 16 bits for every colour.
    room(info.width as usize * info.height as usize * 6)?;
    let (w, h) = decoder.scale(w.try_into()?, h.try_into()?)?;
    let data = decoder.decode()?;
    let image = match decoder.info().map(|i| i.pixel_format) {
        Some(PixelFormat::RGB24) => RgbImage::from_raw(w.into(), h.into(), data).map(DynamicImage::from),
        Some(PixelFormat::L8) => GrayImage::from_raw(w.into(), h.into(), data).map(DynamicImage::from),
        _ => None,
    };
    image.context("This kind of JPEG needs the other decoder.")
}

/// Any format that is known here.
pub fn open(path: &Path) -> Result<Open> {
    static MORE_FORMATS: Once = Once::new();
    MORE_FORMATS.call_once(|| {
        jxl_oxide::integration::register_image_decoding_hook();
        hayro_jpeg2000::integration::register_decoding_hook();
    });
    let mut reader = ImageReader::open(path)?;
    if reader.format() == Some(ImageFormat::Tiff) {
        if let Ok(picture) = tiff(path) {
            return Ok(picture);
        }
    }
    if reader.format().is_none() {
        reader = reader.with_guessed_format()?;
    }
    open_with(reader)
}

fn open_with(mut reader: ImageReader<impl BufRead + Seek>) -> Result<Open> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_PIXELS * 4);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let profile = decoder.icc_profile().ok().flatten();
    check_size(decoder.dimensions())?;
    room(decoder.total_bytes() as usize)?;
    Ok(Open { turn, profile, ..DynamicImage::from_decoder(decoder)?.into() })
}

/// TIFF pictures are stored in strips or tiles, so all processor cores can work on one. Fails for the rarer
/// kinds of TIFF, which the usual decoder may still know.
fn tiff(path: &Path) -> Result<Open> {
    let mut limits = tiff::decoder::Limits::default();
    // No part can be larger than the file.
    limits.intermediate_buffer_size = path.metadata()?.len() as usize;
    let start =
        || -> Result<_> { Ok(tiff::decoder::Decoder::new(BufReader::new(File::open(path)?))?.with_limits(limits.clone())) };
    let mut decoder = start()?;
    let (w, h) = decoder.dimensions()?;
    check_size((w, h))?;
    let (channels, wide) = match decoder.colortype()? {
        ColorType::Gray(bits @ (8 | 16)) => (1, bits == 16),
        ColorType::RGB(bits @ (8 | 16)) => (3, bits == 16),
        ColorType::RGBA(bits @ (8 | 16)) => (4, bits == 16),
        _ => anyhow::bail!("This kind of TIFF needs the other decoder."),
    };
    let planar = decoder.find_tag_unsigned::<u16>(Tag::PlanarConfiguration)?.unwrap_or(1);
    ensure!(planar == 1, "This kind of TIFF needs the other decoder.");
    let turn = decoder.find_tag_unsigned::<u16>(Tag::Orientation)?.and_then(|t| Orientation::from_exif(t as u8));
    let profile = decoder.find_tag(Tag::IccProfile)?.and_then(|p| p.into_u8_vec().ok());

    let (part_w, part_h) = decoder.chunk_dimensions();
    let (across, pixel) = (w.div_ceil(part_w), channels * if wide { 2 } else { 1 });
    let row = w as usize * pixel;
    let mut data = room(row * h as usize)?;
    data.par_chunks_mut(row * part_h as usize).enumerate().try_for_each_init(start, |decoder, (down, out)| -> Result<()> {
        let decoder = decoder.as_mut().ok().context("This file cannot be read.")?;
        for column in 0..across {
            let part = down as u32 * across + column;
            if across == 1 {
                decoder.read_chunk_bytes(part, out)?;
                continue;
            }
            let (w, h) = decoder.chunk_data_dimensions(part);
            let line = w as usize * pixel;
            let mut tile = room(line * h as usize)?;
            decoder.read_chunk_bytes(part, &mut tile)?;
            let left = (column * part_w) as usize * pixel;
            for (from, to) in tile.chunks_exact(line).zip(out.chunks_exact_mut(row)) {
                to[left..left + line].copy_from_slice(from);
            }
        }
        Ok(())
    })?;
    let image = if wide {
        let data: Vec<u16> = data.as_chunks().0.iter().map(|b| u16::from_ne_bytes(*b)).collect();
        match channels {
            1 => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageLuma16),
            3 => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageRgb16),
            _ => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageRgba16),
        }
    } else {
        match channels {
            1 => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageLuma8),
            3 => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageRgb8),
            _ => ImageBuffer::from_raw(w, h, data).map(DynamicImage::ImageRgba8),
        }
    };
    let image = image.context("This file cannot be read.")?;
    Ok(Open { profile, turn: turn.unwrap_or(Orientation::NoTransforms), ..image.into() })
}
