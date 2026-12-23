//! Pictures made from project files, camera RAW files and other formats the web view cannot show.

use image::{DynamicImage, GenericImageView, ImageFormat, Rgb, RgbImage, RgbaImage};
use std::fs;
use std::io::{Cursor, Write};
use std::path::PathBuf;
use tag_core::preview::{text, thumbnail, view};

/// 40x20: red on the left, blue on the right.
fn sample() -> RgbImage {
    RgbImage::from_fn(40, 20, |x, _| if x < 20 { Rgb([220, 20, 20]) } else { Rgb([20, 20, 220]) })
}

fn bytes(format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(vec![]);
    DynamicImage::from(sample()).write_to(&mut out, format).unwrap();
    out.into_inner()
}

struct Dir(tempfile::TempDir);

impl Dir {
    fn new() -> Self {
        Dir(tempfile::tempdir().unwrap())
    }

    fn file(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = self.0.path().join(name);
        fs::write(&path, content).unwrap();
        path
    }

    #[track_caller]
    fn shows_sample(&self, name: &str, content: &[u8]) {
        let picture = view(&self.file(name, content)).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let image = image::load_from_memory(&picture.bytes).unwrap();
        assert_eq!(image.dimensions(), (40, 20), "{name}");
        let (left, right) = (image.get_pixel(4, 10), image.get_pixel(35, 10));
        assert!(left[0] > 180 && left[2] < 70 && right[0] < 70 && right[2] > 180, "{name}: {left:?} {right:?}");
    }
}

fn section(out: &mut Vec<u8>, size: usize, data: &[u8]) {
    out.extend(&(data.len() as u64).to_be_bytes()[8 - size..]);
    out.extend(data);
}

/// Writes a Photoshop file by the published format description.
fn photoshop(big: bool, depth: u16, mode: u16, packed: bool, planes: &[Vec<u8>], resources: &[u8], transparent: bool) -> Vec<u8> {
    let mut f = b"8BPS".to_vec();
    f.extend([0, if big { 2 } else { 1 }, 0, 0, 0, 0, 0, 0]);
    f.extend((planes.len() as u16).to_be_bytes());
    f.extend([0, 0, 0, 20, 0, 0, 0, 40]);
    f.extend(depth.to_be_bytes());
    f.extend(mode.to_be_bytes());
    section(&mut f, 4, &[]);
    section(&mut f, 4, resources);
    let size = if big { 8 } else { 4 };
    let mut layers = vec![];
    section(&mut layers, size, &(if transparent { -1i16 } else { 1 }).to_be_bytes());
    section(&mut f, size, &layers);
    f.extend([0, u8::from(packed)]);
    let rows: Vec<Vec<u8>> = planes
        .iter()
        .flat_map(|p| p.chunks(40))
        .map(|row| row.iter().flat_map(|v| std::iter::repeat_n(*v, depth as usize / 8)).collect())
        .collect();
    if packed {
        // Half of each row as a repeat, half as plain bytes.
        let rows: Vec<Vec<u8>> = rows
            .iter()
            .map(|row| {
                let half = row.len() / 2;
                let mut out = vec![(1 - half as i32) as i8 as u8, row[0], half as u8 - 1];
                out.extend(&row[half..]);
                out
            })
            .collect();
        for row in &rows {
            f.extend(&(row.len() as u32).to_be_bytes()[if big { 0 } else { 2 }..]);
        }
        f.extend(rows.concat());
    } else {
        f.extend(rows.concat());
    }
    f
}

fn planes(change: impl Fn(u8) -> u8) -> Vec<Vec<u8>> {
    (0..3).map(|c| sample().pixels().map(|p| change(p[c])).collect()).collect()
}

#[test]
fn photoshop_in_all_supported_shapes() {
    let dir = Dir::new();
    for big in [false, true] {
        for depth in [8, 16] {
            for packed in [false, true] {
                dir.shows_sample("a.psd", &photoshop(big, depth, 3, packed, &planes(|v| v), &[], false));
            }
        }
    }
    let mut cmyk = planes(|v| v);
    cmyk.push(vec![255; 800]);
    dir.shows_sample("cmyk.psb", &photoshop(true, 8, 4, true, &cmyk, &[], false));
}

#[test]
fn photoshop_keeps_transparency() {
    let dir = Dir::new();
    let mut p = planes(|v| v);
    p.push((0..800).map(|i| if i % 40 < 20 { 255 } else { 0 }).collect());
    let picture = view(&dir.file("t.psd", &photoshop(false, 8, 3, true, &p, &[], true))).unwrap();
    let image = image::load_from_memory(&picture.bytes).unwrap();
    assert_eq!((picture.mime, image.get_pixel(3, 3)[3], image.get_pixel(33, 3)[3]), ("image/png", 255, 0));
}

#[test]
fn photoshop_without_a_finished_picture_uses_its_thumbnail() {
    let mut resources = vec![];
    for (id, data) in [(1057u16, vec![0, 0, 0, 1, 0, 0]), (1036, [vec![0; 28], bytes(ImageFormat::Jpeg)].concat())] {
        resources.extend(b"8BIM");
        resources.extend(id.to_be_bytes());
        resources.extend([0, 0]);
        section(&mut resources, 4, &data);
        resources.extend(vec![0; data.len() % 2]);
    }
    Dir::new().shows_sample("old.psd", &photoshop(false, 8, 3, false, &vec![vec![255; 800]; 3], &resources, false));
}

#[test]
fn damaged_files_give_an_error_instead_of_a_crash() {
    let dir = Dir::new();
    let whole = photoshop(false, 8, 3, true, &planes(|v| v), &[], false);
    for cut in (0..whole.len()).step_by(7) {
        assert!(view(&dir.file("cut.psd", &whole[..cut])).is_err(), "{cut}");
    }
    let raw = raw_file(true);
    for cut in (0..raw.len()).step_by(5) {
        for name in ["cut.nef", "cut.cr3", "cut.raf", "cut.blend", "cut.clip", "cut.indd", "cut.kra", "cut.tif"] {
            let _ = view(&dir.file(name, &raw[..cut]));
        }
    }
}

#[test]
fn drawing_programs() {
    let dir = Dir::new();
    for (name, inside) in [
        ("a.kra", "mergedimage.png"),
        ("a.ora", "mergedimage.png"),
        ("a.sketch", "previews/preview.png"),
        ("a.procreate", "QuickLook/Thumbnail.png"),
        ("a.fig", "thumbnail.png"),
    ] {
        let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
        zip.start_file(inside, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(&bytes(ImageFormat::Png)).unwrap();
        dir.shows_sample(name, &zip.finish().unwrap().into_inner());
    }

    let mut db = rusqlite::Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE CanvasPreview (ImageData BLOB)").unwrap();
    db.execute("INSERT INTO CanvasPreview VALUES (?)", [bytes(ImageFormat::Png)]).unwrap();
    let mut clip = b"CSFCHUNK".to_vec();
    clip.extend([0; 16]);
    for (name, data) in [(b"CHNKHead", vec![1; 40]), (b"CHNKSQLi", db.serialize("main").unwrap().to_vec())] {
        clip.extend(name);
        section(&mut clip, 8, &data);
    }
    dir.shows_sample("a.clip", &clip);

    use base64::prelude::*;
    let encoded = BASE64_STANDARD.encode(bytes(ImageFormat::Jpeg));
    let (a, b) = encoded.split_at(76);
    dir.shows_sample(
        "a.indd",
        format!("\u{1}junk<xmpGImg:image>AAAA</xmpGImg:image><xmpGImg:image>{a}&#xA;{b}</xmpGImg:image>").as_bytes(),
    );

    let upside_down = DynamicImage::from(sample()).flipv().to_rgba8().into_raw();
    let mut picture = [40u32.to_le_bytes(), 20u32.to_le_bytes()].concat();
    picture.extend(upside_down);
    let mut old = b"BLENDER-v405".to_vec();
    let mut new = b"BLENDER17-01v0500".to_vec();
    for (code, data) in [(b"REND", vec![0; 72]), (b"TEST", picture)] {
        old.extend(code);
        old.extend((data.len() as u32).to_le_bytes());
        old.extend([0; 16]);
        old.extend(&data);
        new.extend(code);
        new.extend([0; 12]);
        new.extend((data.len() as u64).to_le_bytes());
        new.extend([0; 8]);
        new.extend(&data);
    }
    dir.shows_sample("a.blend", &old);
    dir.shows_sample("b.blend", &new);
}

/// A TIFF-like RAW file with a small preview, a large one in a sub-directory, and lossless RAW data.
fn raw_file(little: bool) -> Vec<u8> {
    let u16_ = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
    let u32_ = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
    let small = {
        let mut out = Cursor::new(vec![]);
        DynamicImage::from(RgbImage::new(8, 4)).write_to(&mut out, ImageFormat::Jpeg).unwrap();
        out.into_inner()
    };
    let large = bytes(ImageFormat::Jpeg);
    let mut lossless = vec![0xff, 0xd8, 0xff, 0xc3, 0, 4, 1, 1];
    lossless.resize(large.len() + 500, 7);
    let directory = |entries: &[(u16, u16, u32)]| {
        let mut out = u16_(entries.len() as u16).to_vec();
        for (tag, kind, value) in entries {
            out.extend(u16_(*tag));
            out.extend(u16_(*kind));
            out.extend(u32_(1));
            if *kind == 3 {
                out.extend(u16_(*value as u16));
                out.extend([0, 0]);
            } else {
                out.extend(u32_(*value));
            }
        }
        out.extend([0; 4]);
        out
    };
    let (first, second) = (8u32, 8 + 2 + 12 * 4 + 4);
    let data = second + 2 + 12 * 5 + 4;
    let (a, b, c) = (data, data + small.len() as u32, data + (small.len() + large.len()) as u32);
    let mut f = if little { b"II*\0".to_vec() } else { b"MM\0*".to_vec() };
    f.extend(u32_(first));
    f.extend(directory(&[(0x112, 3, 1), (0x14a, 4, second), (0x201, 4, a), (0x202, 4, small.len() as u32)]));
    f.extend(directory(&[
        (0x103, 3, 7),
        (0x111, 4, c),
        (0x117, 4, lossless.len() as u32),
        (0x201, 4, b),
        (0x202, 4, large.len() as u32),
    ]));
    f.extend([small, large, lossless].concat());
    f
}

#[test]
fn camera_raw() {
    let dir = Dir::new();
    dir.shows_sample("a.nef", &raw_file(false));
    dir.shows_sample("a.arw", &raw_file(true));

    let jpeg = bytes(ImageFormat::Jpeg);
    let mut fuji = b"FUJIFILMCCD-RAW ".to_vec();
    fuji.resize(84, 0);
    fuji.extend(100u32.to_be_bytes());
    fuji.extend((jpeg.len() as u32).to_be_bytes());
    fuji.resize(100, 0);
    fuji.extend(&jpeg);
    dir.shows_sample("a.raf", &fuji);

    let mut canon = vec![0, 0, 0, 16];
    canon.extend(b"ftypcrx isom");
    let mut media = jpeg.clone();
    media.extend([9; 300]);
    canon.extend((media.len() as u32 + 8).to_be_bytes());
    canon.extend(b"mdat");
    canon.extend(media);
    dir.shows_sample("a.cr3", &canon);
}

#[test]
fn other_pictures_thumbnails_and_text() {
    let dir = Dir::new();
    for (name, format) in [("a.tif", ImageFormat::Tiff), ("a.tga", ImageFormat::Tga), ("a.qoi", ImageFormat::Qoi)] {
        dir.shows_sample(name, &bytes(format));
    }
    let small = thumbnail(&dir.file("b.png", &bytes(ImageFormat::Png)), 10).unwrap();
    assert_eq!(image::load_from_memory(&small.bytes).unwrap().dimensions(), (10, 5));
    let kept = RgbaImage::from_pixel(4, 4, image::Rgba([9, 9, 9, 100]));
    let mut out = Cursor::new(vec![]);
    kept.write_to(&mut out, ImageFormat::Png).unwrap();
    assert_eq!(thumbnail(&dir.file("c.png", out.get_ref()), 4).unwrap().mime, "image/png");
    assert!(thumbnail(&dir.file("d.zip", b"PK"), 10).is_err());

    assert_eq!(text(&dir.file("a.md", "\u{feff}سلام".as_bytes())).unwrap(), ("سلام".into(), false));
    assert_eq!(text(&dir.file("b.log", &[0xff, 0xfe, b'h', 0, b'i', 0])).unwrap().0, "hi");
    assert!(text(&dir.file("c.log", &vec![b'a'; 300 << 10])).unwrap().1);
}
