//! Turns files the web view cannot show into pictures it can.

mod embedded;
mod psd;
#[cfg(windows)]
mod shell;

use crate::tagfile::split_name;
use anyhow::{Context, Result};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::Path;
use std::sync::Once;

pub struct Picture {
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}

/// The largest picture that can be made from this file.
pub fn view(path: &Path) -> Result<Picture> {
    let name = path.file_name().unwrap_or_default().as_encoded_bytes();
    let found = match split_name(name).1.to_ascii_lowercase().as_slice() {
        b"tif" | b"tiff" | b"tga" | b"exr" | b"hdr" | b"qoi" | b"dds" | b"jxl" | b"jp2" | b"j2k" | b"heic" | b"heif" => {
            decode(path).or_else(|e| system_codec(path).map_err(|_| e)).and_then(encode)
        }
        b"psd" | b"psb" => psd::view(path),
        b"clip" => embedded::clip_studio(path),
        b"indd" => embedded::xmp(path),
        b"blend" => embedded::blender(path),
        b"dng" | b"nef" | b"nrw" | b"cr2" | b"arw" | b"sr2" | b"pef" | b"rw2" | b"orf" | b"raf" | b"srw" | b"cr3" => {
            embedded::raw_photo(path)
        }
        _ => embedded::from_zip(path),
    };
    found.or_else(|e| system(path, 1024).map_err(|_| e))
}

/// A small picture for the grid, or an error if there is none and the file's icon should do.
pub fn thumbnail(path: &Path, size: u32) -> Result<Picture> {
    if let Ok(picture) = system(path, size) {
        return Ok(picture);
    }
    let image = decode(path).or_else(|_| {
        let picture = view(path)?;
        Ok::<_, anyhow::Error>(image::load_from_memory(&picture.bytes)?)
    })?;
    encode(if image.width().max(image.height()) > size { image.thumbnail(size, size) } else { image })
}

/// Opens pictures with the codecs installed in Windows, which is how HEIC photos are read.
#[cfg(windows)]
fn system_codec(path: &Path) -> Result<DynamicImage> {
    shell::decode(path)
}

#[cfg(not(windows))]
fn system_codec(_: &Path) -> Result<DynamicImage> {
    anyhow::bail!("This picture format cannot be shown on this system.")
}

/// The picture Windows Explorer shows, which covers every program that installs a preview.
#[cfg(windows)]
fn system(path: &Path, size: u32) -> Result<Picture> {
    encode(shell::thumbnail(path, size)?)
}

#[cfg(not(windows))]
fn system(_: &Path, _: u32) -> Result<Picture> {
    anyhow::bail!("There is no preview for this file.")
}

fn decode(path: &Path) -> Result<DynamicImage> {
    static MORE_FORMATS: Once = Once::new();
    MORE_FORMATS.call_once(|| {
        jxl_oxide::integration::register_image_decoding_hook();
        hayro_jpeg2000::integration::register_decoding_hook();
    });
    let mut reader = ImageReader::open(path)?;
    if reader.format().is_none() {
        reader = reader.with_guessed_format()?;
    }
    decode_with(reader)
}

fn decode_with<R: Read + std::io::BufRead + Seek>(mut reader: ImageReader<R>) -> Result<DynamicImage> {
    let mut limits = Limits::default();
    limits.max_alloc = Some(2 << 30);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(turn);
    Ok(image)
}

/// JPEG for speed, PNG when transparency would be lost.
fn encode(image: DynamicImage) -> Result<Picture> {
    // JPEG cannot hold more than 65535 pixels a side, and screens do not need them.
    let image = if image.width().max(image.height()) > 16384 { image.thumbnail(16384, 16384) } else { image };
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
    let wide =
        |f: fn([u8; 2]) -> u16| String::from_utf16_lossy(&bytes[2..].as_chunks().0.iter().map(|c| f(*c)).collect::<Vec<_>>());
    let text = match bytes.as_slice() {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        all => String::from_utf8_lossy(all).into_owned(),
    };
    Ok((text, more))
}
