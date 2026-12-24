//! Turns files into pictures for the interface.

mod decode;
mod embedded;
pub mod layers;
mod psd;
#[cfg(windows)]
mod shell;
mod svg;

use crate::formats;
use crate::tagfile::split_name;
use anyhow::{ensure, Context, Result};
use decode::{is_large, Open, Packed};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::metadata::Orientation;
use image::{DynamicImage, ImageFormat, ImageReader, RgbaImage};
use layers::{Area, Layers, OnScreen};
use std::fs::{self, File};
use std::io::{BufReader, Cursor, Read};
use std::path::Path;
use svg::Drawing;

pub(crate) use decode::{within, Shrinking, Size};

/// A picture in a format the web view knows.
#[derive(Debug)]
pub struct Picture {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

/// What the interface shows.
pub enum View {
    /// The web view decodes this itself.
    File(Picture),
    /// The same for an animation. It can be huge, so only the size of the file is told here.
    Moving { mime: &'static str, bytes: u64 },
    /// Pixels to draw as they are, which is quickest. `whole` is the size of the full picture.
    Pixels { image: RgbaImage, whole: Size },
}

/// What was found in a file.
enum Source {
    Packed(Picture),
    Moving(ImageFormat),
    Drawing(Drawing),
    /// Has no finished picture.
    Layers(Layers),
    /// The direction the picture has to be turned in is written elsewhere in the file.
    Turned(Picture, Orientation),
    Open(Open),
}

impl From<DynamicImage> for Source {
    fn from(image: DynamicImage) -> Self {
        Source::Open(image.into())
    }
}

/// The picture for a screen of this size. Pictures with far more pixels than the screen would take the web view long
/// to decode, and a lot of memory.
pub fn view(path: &Path, screen: Size) -> Result<View> {
    let open = match source(path)? {
        Source::Packed(picture) => {
            let small = Packed::new(&picture.bytes)
                .ok()
                .filter(|p| is_large(p.whole, screen))
                .and_then(|p| p.open(Some(screen), Orientation::NoTransforms).ok());
            match small {
                Some(open) => open,
                None => return Ok(View::File(picture)),
            }
        }
        Source::Moving(format) => return Ok(View::Moving { mime: format.to_mime_type(), bytes: path.metadata()?.len() }),
        Source::Drawing(drawing) => {
            let whole = drawing.size();
            let size = if is_large(whole, screen) { within(whole, screen) } else { whole };
            return Ok(View::Pixels { image: drawing.whole(size)?, whole });
        }
        Source::Layers(layers) => {
            let (looks, whole) = (layers.looks(), layers.size);
            let screen = if is_large(whole, screen) { screen } else { whole };
            return Ok(View::Pixels { image: OnScreen::new(layers, screen).draw(&looks)?, whole });
        }
        Source::Turned(picture, turn) => Packed::new(&picture.bytes)?.open(Some(screen), turn)?,
        Source::Open(open) => open,
    };
    Ok(pixels(open, screen))
}

fn pixels(open: Open, screen: Size) -> View {
    let limit = is_large(open.whole, screen).then_some(screen);
    let (image, whole) = open.finish(limit);
    View::Pixels { image: image.into_rgba8(), whole }
}

/// Every pixel of a picture, to look at parts of it closely.
pub enum Whole {
    Pixels(Open),
    Drawing(Drawing),
}

/// Why there is no `whole` of a drawing, which is in here.
#[derive(Debug)]
pub struct OnlyWebView(pub Vec<u8>);

impl std::fmt::Display for OnlyWebView {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Only the web view can draw this.")
    }
}

impl std::error::Error for OnlyWebView {}

pub fn whole(path: &Path) -> Result<Whole> {
    Ok(Whole::Pixels(match source(path)? {
        Source::Drawing(drawing) => return Ok(Whole::Drawing(drawing)),
        // The web view draws the small ones itself, so they were not opened yet.
        Source::Packed(p) if p.mime == formats::mime(b"svg") => {
            return match Drawing::open(&p.bytes) {
                Ok(drawing) => Ok(Whole::Drawing(drawing)),
                Err(_) => Err(OnlyWebView(p.bytes).into()),
            };
        }
        Source::Packed(picture) => {
            let open = Packed::new(&picture.bytes).and_then(|p| p.open(None, Orientation::NoTransforms));
            // The web view knows more formats, and so may the system.
            open.or_else(|e| system_codec(path).map_err(|_| e))?
        }
        Source::Moving(_) => decode::first(path)?,
        Source::Layers(layers) => {
            let (width, height) = layers.size;
            let all = Area { left: 0, top: 0, right: width as i32, bottom: height as i32 };
            DynamicImage::from(layers.draw(&layers.looks(), all)?).into()
        }
        Source::Turned(picture, turn) => Packed::new(&picture.bytes)?.open(None, turn)?,
        Source::Open(open) => open,
    }))
}

/// How large a picture is. Only its start is read, so this is not known for every kind of file.
pub fn size(path: &Path) -> Option<Size> {
    let mut start = vec![];
    File::open(path).ok()?.take(26).read_to_end(&mut start).ok()?;
    psd::size(&start).or_else(|| ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_dimensions().ok())
}

impl Whole {
    /// Pixels of four bytes, in rows that are this wide.
    pub fn of_pixels(width: usize, pixels: Vec<u8>) -> Result<Self> {
        let height = pixels.len() / 4 / width.max(1);
        let image = RgbaImage::from_raw(width as u32, height as u32, pixels).context("This is not a picture.")?;
        Ok(Whole::Pixels(DynamicImage::from(image).into()))
    }

    pub fn of_png(bytes: &[u8]) -> Result<Self> {
        let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)?;
        Ok(Whole::Pixels(image.into()))
    }

    pub fn size(&self) -> Size {
        match self {
            Whole::Pixels(open) => open.size(),
            Whole::Drawing(drawing) => drawing.size(),
        }
    }

    /// Whether nothing in it is transparent. For a drawing, that is not known before it is drawn.
    pub fn is_opaque(&self) -> bool {
        match self {
            Whole::Pixels(open) => open.is_opaque(),
            Whole::Drawing(_) => false,
        }
    }

    /// The part that starts at `at`. It is smaller at the edge of the picture.
    pub fn part(&self, at: Size, size: Size) -> Result<RgbaImage> {
        match self {
            Whole::Pixels(open) => Ok(open.part(at, size)?.into_rgba8()),
            Whole::Drawing(drawing) => {
                let (w, h) = drawing.size();
                ensure!(at.0 < w && at.1 < h && size.0 > 0 && size.1 > 0, "This is outside of the picture.");
                drawing.draw(1.0, at, (size.0.min(w - at.0), size.1.min(h - at.1)))
            }
        }
    }
}

fn source(path: &Path) -> Result<Source> {
    let name = path.file_name().unwrap_or_default().as_encoded_bytes();
    let extension = split_name(name).1.to_ascii_lowercase();
    let found = match extension.as_slice() {
        b"svg" => {
            let bytes = fs::read(path)?;
            let drawing = (bytes.len() > svg::LARGE).then(|| Drawing::open(&bytes).ok()).flatten();
            return Ok(drawing.map_or_else(|| Source::Packed(Picture { mime: formats::mime(b"svg"), bytes }), Source::Drawing));
        }
        e if formats::mime(e).starts_with("image/") => {
            return Ok(match decode::animation(path)? {
                Some(format) => Source::Moving(format),
                None => Source::Packed(Picture { mime: formats::mime(e), bytes: fs::read(path)? }),
            })
        }
        b"tif" | b"tiff" | b"tga" | b"exr" | b"hdr" | b"qoi" | b"dds" | b"jxl" | b"jp2" | b"j2k" | b"heic" | b"heif" => {
            decode::open(path).or_else(|e| system_codec(path).map_err(|_| e)).map(Source::Open)
        }
        b"psd" | b"psb" => psd::view(path),
        b"clip" => embedded::clip_studio(path).map(Source::Packed),
        b"indd" => embedded::xmp(path).map(Source::Packed),
        b"blend" => embedded::blender(path).map(Source::from),
        b"dng" | b"nef" | b"nrw" | b"cr2" | b"arw" | b"sr2" | b"pef" | b"rw2" | b"orf" | b"raf" | b"srw" | b"cr3" => {
            embedded::raw_photo(path)
        }
        _ => embedded::from_zip(path).map(Source::Packed),
    };
    found.or_else(|e| system(path, 1024).map(Source::from).map_err(|_| e))
}

/// A small picture for the grid, or an error if there is none and the file's icon should do.
pub fn thumbnail(path: &Path, size: u32) -> Result<Picture> {
    let limit = Some((size, size));
    if let Ok(image) = system(path, size) {
        return encode(image);
    }
    let open = match source(path)? {
        Source::Packed(p) => match (Packed::new(&p.bytes), image::guess_format(&p.bytes)) {
            (Ok(packed), _) => packed.open(limit, Orientation::NoTransforms)?,
            // Only the web view knows these.
            (_, Err(_) | Ok(ImageFormat::Avif)) => return Ok(p),
            (Err(e), _) => return Err(e),
        },
        Source::Moving(_) => decode::first(path)?,
        Source::Drawing(drawing) => return encode(drawing.whole(within(drawing.size(), (size, size)))?.into()),
        Source::Layers(layers) => {
            // Drawing them would take long for every file in a folder.
            if let Ok(small) = psd::thumbnail(path) {
                return Ok(small);
            }
            let looks = layers.looks();
            DynamicImage::from(OnScreen::new(layers, (size, size)).draw(&looks)?).into()
        }
        Source::Turned(p, turn) => Packed::new(&p.bytes)?.open(limit, turn)?,
        Source::Open(open) => open,
    };
    encode(open.finish(limit).0)
}

/// Something to look at within milliseconds, while the real picture is being made. `known` is a thumbnail made
/// before. There is nothing for pictures that are quick anyway, and for files without a small picture inside. An
/// animation begins with its first picture.
pub fn quick(path: &Path, screen: Size, known: Option<&Picture>) -> Option<View> {
    if decode::animation(path).ok()?.is_some() {
        return Some(pixels(decode::first(path).ok()?, screen));
    }
    let mut start = vec![];
    File::open(path).ok()?.take(256 << 10).read_to_end(&mut start).ok()?;
    let photo = Packed::new(&start).ok();
    let whole = photo.as_ref().map(Packed::size).or_else(|| psd::size(&start));
    if whole.is_some_and(|w| !is_large(w, screen)) {
        return None;
    }
    let image = known
        .and_then(|p| image::load_from_memory(&p.bytes).ok())
        .or_else(|| system_cache(path))
        .or_else(|| photo.and_then(|p| embedded::photo_thumbnail(&start, p.whole, p.turn).ok()))
        .or_else(|| image::load_from_memory(&psd::thumbnail(path).ok()?.bytes).ok())?;
    let whole = whole.unwrap_or((image.width(), image.height()));
    Some(View::Pixels { image: image.into_rgba8(), whole })
}

/// Opens pictures with the codecs installed in Windows, which is how HEIC photos are read.
#[cfg(windows)]
fn system_codec(path: &Path) -> Result<Open> {
    shell::decode(path)
}

#[cfg(not(windows))]
fn system_codec(_: &Path) -> Result<Open> {
    anyhow::bail!("This picture format cannot be shown on this system.")
}

/// The picture Windows Explorer shows, which covers every program that installs a preview.
#[cfg(windows)]
fn system(path: &Path, size: u32) -> Result<DynamicImage> {
    shell::thumbnail(path, size, false)
}

#[cfg(not(windows))]
fn system(_: &Path, _: u32) -> Result<DynamicImage> {
    anyhow::bail!("There is no preview for this file.")
}

/// The same, but only if Explorer has made it before.
#[cfg(windows)]
fn system_cache(path: &Path) -> Option<DynamicImage> {
    shell::thumbnail(path, 256, true).ok()
}

#[cfg(not(windows))]
fn system_cache(_: &Path) -> Option<DynamicImage> {
    None
}

/// JPEG for speed, PNG when transparency would be lost.
fn encode(image: DynamicImage) -> Result<Picture> {
    let mut out = Cursor::new(vec![]);
    let transparent = image.color().has_alpha() && image.to_rgba8().pixels().any(|p| p[3] != 255);
    if transparent {
        image.to_rgba8().write_with_encoder(PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Sub))?;
        return Ok(Picture { mime: "image/png", bytes: out.into_inner() });
    }
    image.to_rgb8().write_with_encoder(JpegEncoder::new_with_quality(&mut out, 90))?;
    Ok(Picture { mime: "image/jpeg", bytes: out.into_inner() })
}

/// Recognises a finished JPEG or PNG taken out of another file.
fn finished(bytes: Vec<u8>) -> Result<Picture> {
    let mime = match bytes.as_slice() {
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        _ => anyhow::bail!("There is no preview in this file."),
    };
    Ok(Picture { mime, bytes })
}

/// The start of a text file, and whether there is more.
pub fn text(path: &Path) -> Result<(String, bool)> {
    const SHOWN: u64 = 256 << 10;
    let file = File::open(path).context("This file cannot be read.")?;
    let more = file.metadata()?.len() > SHOWN;
    let mut bytes = vec![];
    BufReader::new(file).take(SHOWN).read_to_end(&mut bytes)?;
    Ok((crate::text::decode(&bytes, !more), more))
}
