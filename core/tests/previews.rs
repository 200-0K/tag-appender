//! Pictures made from project files, camera RAW files and other formats the web view cannot show.

use image::{DynamicImage, GenericImageView, ImageFormat, Rgb, RgbImage, RgbaImage};
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use tag_core::preview::{quick, text, thumbnail, view, whole, View};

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

    /// Each gets a new place, because a virus scanner can still be busy with an earlier file of the same name.
    fn file(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = tempfile::tempdir_in(&self.0).unwrap().keep().join(name);
        fs::write(&path, content).unwrap();
        path
    }

    /// Checks it on a screen that is large enough, on one that is not, and close up.
    #[track_caller]
    fn shows_sample(&self, name: &str, content: &[u8]) {
        let path = self.file(name, content);
        for (screen, size) in [((1000, 1000), (40, 20)), ((10, 10), (10, 5))] {
            let (image, whole) = seen(&path, screen);
            assert_eq!((image.dimensions(), whole), (size, (40, 20)), "{name} on {screen:?}");
            let (left, right) = (image.get_pixel(size.0 / 10, size.1 / 2), image.get_pixel(size.0 * 9 / 10, size.1 / 2));
            assert!(left[0] > 180 && left[2] < 70 && right[0] < 70 && right[2] > 180, "{name} on {screen:?}: {left:?} {right:?}");
        }
        let part = whole(&path).unwrap().part((18, 15), (10, 10)).unwrap();
        let (left, right) = (part.get_pixel(0, 0), part.get_pixel(9, 4));
        assert_eq!(part.dimensions(), (10, 5), "{name}");
        assert!(left[0] > 150 && left[2] < 100 && right[0] < 70 && right[2] > 180, "{name} close up: {left:?} {right:?}");
    }
}

/// What the interface shows, and the size of the whole picture.
#[track_caller]
fn seen(path: &Path, screen: (u32, u32)) -> (DynamicImage, (u32, u32)) {
    match view(path, screen).unwrap_or_else(|e| panic!("{}: {e:#}", path.display())) {
        View::Moving { .. } => panic!("{} is an animation", path.display()),
        View::File(picture) => {
            let image = image::load_from_memory(&picture.bytes).unwrap();
            let size = image.dimensions();
            (image, size)
        }
        View::Pixels { image, whole } => (image.into(), whole),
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
    let path = dir.file("t.psd", &photoshop(false, 8, 3, true, &p, &[], true));
    let (image, _) = seen(&path, (100, 100));
    assert_eq!((image.get_pixel(3, 3)[3], image.get_pixel(33, 3)[3]), (255, 0));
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
    let dir = Dir::new();
    let content = photoshop(false, 8, 3, false, &vec![vec![255; 800]; 3], &resources, false);
    dir.shows_sample("old.psd", &content);
    let small = quick(&dir.file("quick.psd", &content), (10, 10), None);
    assert!(matches!(small, Some(View::Pixels { whole: (40, 20), .. })));
}

#[test]
fn damaged_files_give_an_error_instead_of_a_crash() {
    let dir = Dir::new();
    let whole = photoshop(false, 8, 3, true, &planes(|v| v), &[], false);
    for cut in (0..whole.len()).step_by(7) {
        assert!(view(&dir.file("cut.psd", &whole[..cut]), (10, 10)).is_err(), "{cut}");
    }
    let raw = raw_file(true);
    let photo = with_exif(&bytes(ImageFormat::Jpeg), 6);
    for cut in (0..photo.len()).step_by(3) {
        let path = dir.file("cut.jpg", &photo[..cut]);
        let _ = (view(&path, (10, 10)), quick(&path, (10, 10), None), thumbnail(&path, 10));
    }
    // Sizes that no computer has room for.
    let (mut photo, mut design) = (photo, whole.clone());
    let frame = photo.windows(4).rposition(|w| w == [0xff, 0xc0, 0, 17]).unwrap();
    photo[frame + 5..frame + 9].fill(0xff);
    design[14..22].copy_from_slice(&[0, 0, 0x50, 0, 0, 0, 0x50, 0]);
    for (name, content) in [("huge.jpg", photo), ("huge.psd", design)] {
        let path = dir.file(name, &content);
        assert!(!matches!(view(&path, (10, 10)), Ok(View::Pixels { .. })) && thumbnail(&path, 10).is_err(), "{name}");
    }
    let tiles = tiff(true, (16, 16), 8);
    for cut in (0..tiles.len()).step_by(11) {
        let _ = view(&dir.file("tiles.tif", &tiles[..cut]), (10, 10));
    }
    for cut in (0..raw.len()).step_by(5) {
        for name in ["cut.nef", "cut.cr3", "cut.raf", "cut.blend", "cut.clip", "cut.indd", "cut.kra", "cut.tif"] {
            let _ = view(&dir.file(name, &raw[..cut]), (10, 10));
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

/// An uncompressed colour TIFF, stored in strips or tiles of this size.
fn tiff(tiled: bool, (part_w, part_h): (u32, u32), bits: u16) -> Vec<u8> {
    let (sample, across, down) = (sample(), 40u32.div_ceil(part_w), 20u32.div_ceil(part_h));
    let part = |n: u32| -> Vec<u8> {
        let (left, top) = (n % across * part_w, n / across * part_h);
        // Tiles are always complete, while the last strip ends with the picture.
        let bottom = if tiled { top + part_h } else { (top + part_h).min(20) };
        (top..bottom)
            .flat_map(|y| (left..left + part_w).map(move |x| (x, y)))
            .flat_map(|(x, y)| sample.get_pixel_checked(x, y).map_or([0; 3], |p| p.0))
            .flat_map(|v| std::iter::repeat_n(v, bits as usize / 8))
            .collect()
    };
    let parts: Vec<Vec<u8>> = (0..across * down).map(part).collect();
    let mut f = b"II*\0\x08\0\0\0".to_vec();
    let count = parts.len() as u32;
    let entries = 10 + u32::from(tiled);
    let lists = 8 + 2 + entries * 12 + 4;
    let mut at = lists + count * 8;
    let (starts, sizes): (Vec<u32>, Vec<u32>) = parts
        .iter()
        .map(|p| {
            at += p.len() as u32;
            (at - p.len() as u32, p.len() as u32)
        })
        .unzip();
    let value = |list: &[u32], place: u32| if count == 1 { list[0] } else { place };
    let mut all = vec![(256, 1, 40), (257, 1, 20), (258, 1, bits as u32), (259, 1, 1), (262, 1, 2), (277, 1, 3), (284, 1, 1)];
    let (from, len) = (value(&starts, lists), value(&sizes, lists + count * 4));
    if tiled {
        all.extend([(322, 1, part_w), (323, 1, part_h), (324, count, from), (325, count, len)]);
    } else {
        all.extend([(273, count, from), (278, 1, part_h), (279, count, len)]);
        all.sort();
    }
    f.extend((all.len() as u16).to_le_bytes());
    for (tag, count, value) in all {
        f.extend((tag as u16).to_le_bytes());
        f.extend(4u16.to_le_bytes());
        f.extend(count.to_le_bytes());
        f.extend(value.to_le_bytes());
    }
    f.extend([0; 4]);
    f.extend(starts.iter().chain(&sizes).flat_map(|n| n.to_le_bytes()));
    f.extend(parts.concat());
    f
}

#[test]
fn tiff_in_strips_and_tiles() {
    let dir = Dir::new();
    for bits in [8, 16] {
        dir.shows_sample("one.tif", &tiff(false, (40, 20), bits));
        dir.shows_sample("strips.tif", &tiff(false, (40, 7), bits));
        dir.shows_sample("tiles.tif", &tiff(true, (16, 16), bits));
    }
}

/// Adds what cameras write: the direction, and a small picture with black bars.
fn with_exif(jpeg: &[u8], turn: u32) -> Vec<u8> {
    let mut small = RgbImage::new(16, 12);
    image::imageops::replace(&mut small, &image::imageops::thumbnail(&sample(), 16, 8), 0, 2);
    let mut thumbnail = Cursor::new(vec![]);
    DynamicImage::from(small).write_to(&mut thumbnail, ImageFormat::Jpeg).unwrap();
    let thumbnail = thumbnail.into_inner();
    let mut exif = b"Exif\0\0II*\0\x08\0\0\0".to_vec();
    let mut directory = |entries: &[(u16, u32)], next: u32| {
        exif.extend((entries.len() as u16).to_le_bytes());
        for (tag, value) in entries {
            exif.extend(tag.to_le_bytes());
            exif.extend([if *tag == 0x112 { 3 } else { 4 }, 0, 1, 0, 0, 0]);
            exif.extend(value.to_le_bytes());
        }
        exif.extend(next.to_le_bytes());
    };
    directory(&[(0x112, turn)], 26);
    directory(&[(0x201, 56), (0x202, thumbnail.len() as u32)], 0);
    exif.extend(thumbnail);
    let mut out = vec![0xff, 0xd8, 0xff, 0xe1];
    out.extend((exif.len() as u16 + 2).to_be_bytes());
    out.extend(exif);
    out.extend(&jpeg[2..]);
    out
}

#[test]
fn turned_photos_and_their_quick_previews() {
    let dir = Dir::new();
    let path = dir.file("a.jpg", &with_exif(&bytes(ImageFormat::Jpeg), 6));
    let Some(View::Pixels { image: small, whole: quick_whole }) = quick(&path, (10, 10), None) else {
        panic!("no quick preview")
    };
    let (image, whole) = seen(&path, (10, 10));
    assert_eq!((image.dimensions(), whole, small.dimensions(), quick_whole), ((5, 10), (20, 40), (8, 16), (20, 40)));
    // Turned to the right, what was on the left is on top. The black bars are gone.
    for image in [&image, &DynamicImage::from(small)] {
        let (top, bottom) = (image.get_pixel(0, 0), image.get_pixel(image.width() - 1, image.height() - 1));
        assert!(top[0] > 150 && top[2] < 90 && bottom[2] > 150 && bottom[0] < 90, "{top:?} {bottom:?}");
    }
    assert!(quick(&path, (100, 100), None).is_none(), "a small picture is quick anyway");
    let path = dir.file("b.jpg", &bytes(ImageFormat::Jpeg));
    assert!(quick(&path, (10, 10), None).is_none());
    let known = thumbnail(&path, 20).unwrap();
    assert!(matches!(quick(&path, (10, 10), Some(&known)), Some(View::Pixels { whole: (40, 20), .. })));
}

#[test]
fn parts_of_turned_photos() {
    let dir = Dir::new();
    // Blocks of 8 pixels survive as JPEG.
    let blocks = RgbImage::from_fn(40, 24, |x, y| Rgb([(x / 8 * 60) as u8, (y / 8 * 120) as u8, 0]));
    let mut jpeg = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 100).encode_image(&blocks).unwrap();
    for turn in 1..=8 {
        let path = dir.file("a.jpg", &with_exif(&jpeg, turn));
        let parts = whole(&path).unwrap();
        let (all, more) = (parts.part((0, 0), (99, 99)).unwrap(), parts.part((9, 3), (99, 13)).unwrap());
        assert_eq!(all.dimensions(), if turn < 5 { (40, 24) } else { (24, 40) });
        assert_eq!(all, seen_by_others(&path), "direction {turn}");
        assert!(more == image::imageops::crop_imm(&all, 9, 3, all.width() - 9, 13).to_image(), "direction {turn}");
        assert!(parts.part((all.width(), 0), (5, 5)).is_err() && parts.part((0, 0), (0, 5)).is_err());
    }
}

/// The picture as the image library turns it.
fn seen_by_others(path: &Path) -> RgbaImage {
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::open(path).unwrap().into_decoder().unwrap();
    let turn = decoder.orientation().unwrap();
    let mut image = DynamicImage::from_decoder(decoder).unwrap();
    image.apply_orientation(turn);
    image.into_rgba8()
}

#[test]
fn colour_profiles_are_applied() {
    use image::ImageEncoder;
    // A profile that takes red for green and the other way round.
    let mut odd = moxcms::ColorProfile::new_srgb();
    std::mem::swap(&mut odd.red_colorant, &mut odd.green_colorant);
    let profile = odd.encode().unwrap();
    let red = RgbImage::from_pixel(40, 20, Rgb([200, 30, 30]));
    let mut out = vec![];
    let mut encoder = image::codecs::png::PngEncoder::new(&mut out);
    encoder.set_icc_profile(profile.clone()).unwrap();
    encoder.write_image(&red, 40, 20, image::ExtendedColorType::Rgb8).unwrap();
    let mut resources = b"8BIM\x04\x0f\0\0".to_vec();
    section(&mut resources, 4, &profile);
    let planes = [200, 30, 30].map(|v| vec![v; 800]);
    let dir = Dir::new();
    for (name, content) in [("a.png", out), ("a.psd", photoshop(false, 8, 3, false, &planes, &resources, false))] {
        let path = dir.file(name, &content);
        let pixel = seen(&path, (10, 10)).0.get_pixel(5, 2);
        let close = *whole(&path).unwrap().part((9, 9), (2, 2)).unwrap().get_pixel(1, 1);
        for pixel in [pixel, close] {
            assert!(pixel[0].abs_diff(30) < 3 && pixel[1].abs_diff(200) < 3, "{name}: {pixel:?}");
        }
    }
}

#[test]
fn animations_are_left_to_the_web_view() {
    let frame = || image::Frame::new(DynamicImage::from(sample()).to_rgba8());
    let mut gif = vec![];
    image::codecs::gif::GifEncoder::new(&mut gif).encode_frames([frame(), frame()]).unwrap();
    let dir = Dir::new();
    let path = dir.file("a.gif", &gif);
    assert!(matches!(view(&path, (10, 10)), Ok(View::Moving { mime: "image/gif", bytes }) if bytes == gif.len() as u64));
    // The first picture is there at once, even if the rest is not.
    let cut = dir.file("cut.gif", &gif[..gif.len() / 2 + 20]);
    for path in [&path, &cut] {
        let Some(View::Pixels { image, whole }) = quick(path, (500, 500), None) else { panic!("no first picture") };
        assert_eq!((image.dimensions(), whole), (sample().dimensions(), sample().dimensions()));
    }
    assert_eq!(image::load_from_memory(&thumbnail(&path, 10).unwrap().bytes).unwrap().dimensions(), (10, 5));
}

#[test]
fn large_drawings_do_not_burden_the_web_view() {
    let dir = Dir::new();
    let drawing = |inside: &str, more: usize| {
        format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 3000 2000">{inside}<!--{}--></svg>"##, " ".repeat(more))
    };
    // Red on the left and half see-through blue on the right, with a green line across all of it.
    let inside = r##"<path d="M0 0h1500v2000h-1500z" fill="#f00"/><path d="M1500 0h1500v2000h-1500z" fill="#00f" opacity=".5"/>
        <path d="M0 0L3000 2000" stroke="#0f0" stroke-width="40"/>"##;
    let small = dir.file("small.svg", drawing(inside, 0).as_bytes());
    assert!(matches!(view(&small, (600, 600)), Ok(View::File(p)) if p.mime == "image/svg+xml"));

    let large = dir.file("large.svg", drawing(inside, 600 << 10).as_bytes());
    let (image, size) = seen(&large, (600, 600));
    let image = image.into_rgba8();
    assert_eq!((image.dimensions(), size), ((600, 400), (3000, 2000)));
    for y in 0..400 {
        let far = |x: u32| (x as f32 / 1.5 - y as f32).abs() > 8.0;
        assert!(!far(100) || image[(100, y)].0 == [255, 0, 0, 255], "{y}: {:?}", image[(100, y)]);
        assert!(!far(500) || matches!(image[(500, y)].0, [0, 0, 255, 127..=128]), "{y}: {:?}", image[(500, y)]);
    }
    assert_eq!(image[(300, 200)].0, [0, 255, 0, 255]);

    let whole = whole(&large).unwrap();
    let part = whole.part((1400, 900), (512, 512)).unwrap();
    assert_eq!((part[(0, 300)].0, part[(100, 100)].0, part.dimensions()), ([255, 0, 0, 255], [0, 255, 0, 255], (512, 512)));
    assert_eq!(whole.part((2900, 1900), (512, 512)).unwrap().dimensions(), (100, 100));
    assert!(whole.part((3000, 0), (512, 512)).is_err());
    assert_eq!(image::load_from_memory(&thumbnail(&large, 90).unwrap().bytes).unwrap().dimensions(), (90, 60));

    // The web view knows best which font has these letters, and only it can show the others.
    let many = |start: &str, end: &str, count: usize| start.repeat(count) + "<path d='M0 0h9v9z'/>" + &end.repeat(count);
    let chain = |of: &dyn Fn(usize) -> String| (1..50_000).map(of).collect::<String>();
    let web = [
        "<text x='9' y='99' font-size='80'>Tag \u{e000}</text>".to_string(),
        "<foreignObject width='900' height='900'><p xmlns='http://www.w3.org/1999/xhtml'>Label</p></foreignObject>".into(),
        "<rect width='900' height='900' fill='var(--none, #0a0)'/>".into(),
        "<text x='9' y='99' font-family='No such font'>Tag</text>".into(),
        "<style>rect { fill: var(--none, #0a0) }</style><rect width='900' height='900'/>".into(),
        "<style>@media print { rect { fill: red } }</style><rect width='900' height='900'/>".into(),
        "<rect width='900' height='900' style='filter: blur(9px)'/>".into(),
        "<image width='900' height='900' href='data:image/avif;base64,AAAA'/>".into(),
        // Each of these could take more of the stack than there is, and end the app.
        many("<g>", "</g>", 60),
        many("<g>", "</g>", 90_000),
        "<text>".to_string() + &many("<tspan>", "</tspan>", 90_000) + "</text>",
        chain(&|i| format!("<mask id='m{i}'><path d='M0 0h9v9z' mask='url(#m{})'/></mask>", i - 1)),
        chain(&|i| format!("<pattern id='p{i}'><path d='M0 0h9v9z' fill='url(#p{})'/></pattern>", i - 1)),
        chain(&|i| format!("<clipPath id='c{i}' clip-path='url(#c{})'><path d='M0 0h9v9z'/></clipPath>", i - 1)),
        chain(&|i| format!("<clipPath id='c{i}'><use href='#u{i}'/></clipPath><path id='u{i}' clip-path='url(#c{})'/>", i - 1)),
        chain(&|i| format!("<g id='u{i}'><use href='#u{}'/></g>", i - 1)) + "<use href='#u49999'/>",
    ];
    for (i, inside) in web.iter().enumerate() {
        let path = dir.file(&format!("web {i}.svg"), drawing(inside, 600 << 10).as_bytes());
        assert!(matches!(view(&path, (600, 600)), Ok(View::File(_))), "{}", &inside[..90.min(inside.len())]);
    }
    // As deep as it gets, and a chain without an end, which the library follows step by step.
    let gradients = chain(&|i| format!("<linearGradient id='l{i}' href='#l{}'/>", i - 1));
    let deep = "<clipPath id='c'>".to_string()
        + &many("<g opacity='.9'>", "</g>", 1)
        + "</clipPath>"
        + &many("<g opacity='.9' clip-path='url(#c)'>", "</g>", 47)
        + "<rect width='9' height='9' fill='url(#l49999)'/>";
    let path = dir.file("deep enough.svg", drawing(&(gradients + &deep), 600 << 10).as_bytes());
    assert!(matches!(view(&path, (600, 600)), Ok(View::Pixels { .. })));

    // What cannot be read here is left to the web view, which says so if it cannot either.
    let cut = dir.file("cut.svg", &drawing(inside, 600 << 10).as_bytes()[..590 << 10]);
    let unclosed = dir.file("unclosed.svg", drawing(&"<g>".repeat(300_000), 0).as_bytes());
    assert!(matches!(view(&unclosed, (600, 600)), Ok(View::File(_))));
    assert!(matches!(view(&cut, (600, 600)), Ok(View::File(_))));
}
