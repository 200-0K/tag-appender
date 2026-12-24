//! Pictures that are written to new files.

use image::{DynamicImage, GrayImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::time::Duration;
use tag_core::export::{Cut, Format, Frame, Seen, Turns, View};
use tag_core::preview::{whole, Whole};

fn opened(name: &str, content: &[u8]) -> Whole {
    let dir = tempfile::tempdir().unwrap();
    let path: PathBuf = dir.path().join(name);
    std::fs::write(&path, content).unwrap();
    whole(&path).unwrap()
}

fn packed(image: impl Into<DynamicImage>, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(vec![]);
    image.into().write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn written(seen: Seen, format: Format) -> DynamicImage {
    cut(seen, format, None, None).unwrap()
}

/// `area` is left, top, width and height, on a picture `of` some size.
fn cut(seen: Seen, format: Format, area: Option<([u32; 4], (u32, u32))>, longest: Option<u32>) -> anyhow::Result<DynamicImage> {
    let area = area.map(|([x, y, w, h], of)| Frame { at: (x, y), size: (w, h), of });
    let view = View::new(seen, &Cut { area, longest, limit: None })?;
    let mut out = vec![];
    view.write(format, 92, &mut out, &|_, _| Ok(()))?;
    let kind = [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP][format as usize];
    assert_eq!(image::guess_format(&out).unwrap(), kind);
    let image = image::load_from_memory(&out).unwrap();
    assert_eq!((image.width(), image.height()), view.size());
    Ok(image)
}

#[test]
fn a_limit_makes_nothing_larger() {
    let icon =
        opened("猫.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="12"><path d="M0 0h24v12z"/></svg>"#);
    let photo = opened("a.png", &packed(RgbImage::new(200, 100), ImageFormat::Png));
    let size = |seen, longest, limit| View::new(seen, &Cut { area: None, longest, limit }).unwrap().size();
    let (icon, photo) = (Seen::Picture(&icon), Seen::Picture(&photo));
    assert_eq!(size(icon, None, Some(1080)), (24, 12));
    assert_eq!(size(icon, Some(96), None), (96, 48), "a wanted size is something else");
    assert_eq!((size(icon, None, Some(12)), size(photo, None, Some(50))), ((12, 6), (50, 25)));
    assert_eq!(size(photo, None, Some(1080)), (200, 100));
}

/// How far apart two pictures are on average and at most, as far as it can be seen: the fainter a colour, the less it
/// counts.
fn difference(a: &DynamicImage, b: &DynamicImage) -> (f32, f32) {
    let (a, b) = (a.to_rgba8(), b.to_rgba8());
    assert_eq!(a.dimensions(), b.dimensions());
    let on = |p: &Rgba<u8>, c: usize, below: f32| (p[c] as f32 * p[3] as f32 + below * (255 - p[3]) as f32) / 255.0;
    let apart = |(a, b)| [0, 1, 2].map(|c| [0.0, 255.0].map(|below| (on(a, c, below) - on(b, c, below)).abs()));
    let all: Vec<f32> = a.pixels().zip(b.pixels()).flat_map(apart).flatten().collect();
    (all.iter().sum::<f32>() / all.len() as f32, all.into_iter().fold(0.0, f32::max))
}

#[test]
fn a_png_has_the_same_pixels_and_no_more_channels_than_it_needs() {
    let colours = RgbImage::from_fn(31, 17, |x, y| Rgb([x as u8 * 8, y as u8 * 15, 77]));
    let written_colours = written(Seen::Picture(&opened("a.bmp", &packed(colours.clone(), ImageFormat::Bmp))), Format::Png);
    assert_eq!(written_colours, DynamicImage::from(colours.clone()));

    let clear = RgbaImage::from_fn(31, 17, |x, y| Rgba([x as u8 * 8, y as u8 * 15, 77, x as u8 * 8]));
    let written_clear = written(Seen::Picture(&opened("a.tga", &packed(clear.clone(), ImageFormat::Tga))), Format::Png);
    assert_eq!(written_clear, DynamicImage::from(clear));

    let opaque = DynamicImage::from(colours.clone()).into_rgba8();
    let written_opaque = written(Seen::Picture(&opened("a.png", &packed(opaque, ImageFormat::Png))), Format::Png);
    assert_eq!(written_opaque, DynamicImage::from(colours), "nothing in it is transparent");

    let grey = GrayImage::from_fn(9, 9, |x, y| [(x * y) as u8].into());
    let written_grey = written(Seen::Picture(&opened("a.png", &packed(grey.clone(), ImageFormat::Png))), Format::Png);
    assert_eq!(written_grey.into_rgb8(), DynamicImage::from(grey).into_rgb8());
}

#[test]
fn a_large_picture_is_written_in_parts() {
    // More than fits into one part.
    let large = RgbImage::from_fn(20_000, 450, |x, y| Rgb([x as u8, y as u8, (x / 256) as u8]));
    let picture = opened("a.bmp", &packed(large.clone(), ImageFormat::Bmp));
    let told = std::cell::RefCell::new(vec![]);
    let mut out = vec![];
    let progress = |done, all| {
        told.borrow_mut().push((done, all));
        Ok(())
    };
    let view = View::new(Seen::Picture(&picture), &Cut::default()).unwrap();
    view.write(Format::Png, 92, &mut out, &progress).unwrap();
    assert_eq!(*told.borrow(), [(0, 450), (419, 450), (450, 450)]);
    assert!(image::load_from_memory(&out).unwrap().into_rgb8() == large);
    assert!(view.pixels(&|_, _| Ok(())).unwrap() == DynamicImage::from(large).into_rgba8());

    let stop = |done, _| if done > 0 { anyhow::bail!("stopped") } else { Ok(()) };
    assert_eq!(view.write(Format::Jpg, 92, &mut vec![], &stop).unwrap_err().to_string(), "stopped");
}

#[test]
fn in_a_jpg_empty_areas_are_white() {
    let clear = RgbaImage::from_fn(64, 16, |x, _| match x / 16 {
        0 => Rgba([0, 0, 0, 0]),
        1 => Rgba([0, 0, 0, 128]),
        2 => Rgba([200, 0, 0, 255]),
        _ => Rgba([255, 255, 255, 10]),
    });
    let image = written(Seen::Picture(&opened("a.png", &packed(clear, ImageFormat::Png))), Format::Jpg).into_rgb8();
    let expected = [[255; 3], [127; 3], [200, 0, 0], [255; 3]];
    for (x, expected) in [8, 24, 40, 56].into_iter().zip(expected) {
        let pixel = image.get_pixel(x, 8).0;
        assert!(pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 4), "{pixel:?} instead of {expected:?}");
    }
    let wide = opened("a.png", &packed(GrayImage::new(70_000, 1), ImageFormat::Png));
    for format in [Format::Jpg, Format::Webp] {
        let error = cut(Seen::Picture(&wide), format, None, None).unwrap_err();
        assert_eq!(error.to_string(), "This picture is too large for this format. A PNG can hold it.");
        assert!(cut(Seen::Picture(&wide), format, None, Some(1000)).is_ok(), "a smaller one fits");
    }
}

#[test]
fn drawings_and_animations_can_be_saved_too() {
    let svg =
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="10" height="10" fill="#c00"/></svg>"##;
    let image = written(Seen::Picture(&opened("a.svg", svg)), Format::Png).into_rgba8();
    assert_eq!((image.dimensions(), image[(3, 3)].0, image[(15, 3)].0), ((20, 10), [204, 0, 0, 255], [0; 4]));

    let mut gif = vec![];
    let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
    for colour in [[200, 0, 0, 255], [0, 0, 200, 255]] {
        encoder.encode_frame(image::Frame::new(RgbaImage::from_pixel(8, 8, Rgba(colour)))).unwrap();
    }
    drop(encoder);
    let image = written(Seen::Picture(&opened("a.gif", &gif)), Format::Png).into_rgb8();
    assert_eq!((image.dimensions(), image[(4, 4)].0), ((8, 8), [200, 0, 0]), "the first picture");
}

#[test]
fn a_part_can_be_cut_out() {
    let colours = RgbaImage::from_fn(300, 200, |x, y| Rgba([x as u8, y as u8, 77, 255 - (x / 2) as u8]));
    let picture = opened("a.png", &packed(colours.clone(), ImageFormat::Png));
    let part = |area| cut(Seen::Picture(&picture), Format::Png, Some(area), None);
    let real = |x, y, w, h| DynamicImage::from(image::imageops::crop_imm(&colours, x, y, w, h).to_image());
    assert_eq!(part(([10, 20, 111, 50], (300, 200))).unwrap(), real(10, 20, 111, 50));
    assert_eq!(part(([299, 199, 1, 1], (300, 200))).unwrap(), real(299, 199, 1, 1));
    assert_eq!(part(([250, 150, 900, 900], (300, 200))).unwrap(), real(250, 150, 50, 50), "never more than there is");
    assert_eq!(part(([1000, 1000, 1, 1], (300, 200))).unwrap(), real(299, 199, 1, 1));
    assert_eq!(part(([5, 10, 50, 25], (150, 100))).unwrap(), real(10, 20, 100, 50), "seen in half the size");
    let small = opened("b.png", &packed(RgbaImage::new(21, 11), ImageFormat::Png));
    let frame = Some(([0, 0, 10, 10], (20, 10)));
    let part_of_small = cut(Seen::Picture(&small), Format::Png, frame, None).unwrap();
    assert_eq!((part_of_small.width(), part_of_small.height()), (11, 11), "the size on screen can be rounded differently");
    let error = part(([0, 0, 10, 10], (200, 300))).unwrap_err().to_string();
    assert_eq!(error, "This picture was changed by another program in the meantime.");
}

#[test]
fn a_smaller_picture_looks_the_same_as_one_that_is_shrunk_at_once() {
    // More than one part, with an edge in it and something transparent.
    let colours = RgbaImage::from_fn(9000, 1000, |x, y| match (x / 700 + y / 150) % 3 {
        0 => Rgba([200, (y / 8) as u8, 40, 255]),
        1 => Rgba([(x / 36) as u8, 90, 160, 255]),
        _ => Rgba([20, 200, 90, (x / 36) as u8]),
    });
    let picture = opened("a.tga", &packed(colours.clone(), ImageFormat::Tga));
    let small = cut(Seen::Picture(&picture), Format::Webp, None, Some(900)).unwrap();
    let mut expected = DynamicImage::new_rgba8(900, 100);
    let colours = DynamicImage::from(colours);
    fast_image_resize::Resizer::new().resize(&colours, &mut expected, None).unwrap();
    let (average, most) = difference(&small, &expected);
    // The width and the height are done in another order, which shows a little at sharp corners.
    assert!(average < 0.1 && most < 8.0, "{average} {most}");

    let area = Some(([1000, 500, 3000, 500], (9000, 1000)));
    let part = cut(Seen::Picture(&picture), Format::Png, area, Some(300)).unwrap();
    let mut expected = DynamicImage::new_rgba8(300, 50);
    fast_image_resize::Resizer::new().resize(&colours.crop_imm(1000, 500, 3000, 500), &mut expected, None).unwrap();
    let (average, most) = difference(&part, &expected);
    assert!(average < 0.1 && most < 8.0, "{average} {most}");

    let little = opened("a.png", &packed(RgbImage::new(30, 20), ImageFormat::Png));
    let same = cut(Seen::Picture(&little), Format::Jpg, None, Some(20_000)).unwrap();
    assert_eq!((same.width(), same.height()), (30, 20), "nothing is made up");
}

#[test]
fn a_webp_has_the_same_pixels() {
    let clear = RgbaImage::from_fn(31, 17, |x, y| Rgba([x as u8 * 8, y as u8 * 15, 77, 1 + x as u8 * 8]));
    let image = written(Seen::Picture(&opened("a.png", &packed(clear.clone(), ImageFormat::Png))), Format::Webp);
    assert_eq!(image, DynamicImage::from(clear));
    let colours = RgbImage::from_fn(31, 17, |x, y| Rgb([x as u8 * 8, y as u8 * 15, 77]));
    let image = written(Seen::Picture(&opened("a.bmp", &packed(colours.clone(), ImageFormat::Bmp))), Format::Webp);
    assert_eq!(image, DynamicImage::from(colours), "without a channel for nothing");
}

#[test]
fn a_drawing_is_sharp_in_every_size() {
    let svg =
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="10" height="10" fill="#c00"/></svg>"##;
    let drawing = opened("a.svg", svg);
    let large = cut(Seen::Picture(&drawing), Format::Png, None, Some(2000)).unwrap().into_rgba8();
    assert_eq!((large.dimensions(), large[(999, 500)].0, large[(1000, 500)].0), ((2000, 1000), [204, 0, 0, 255], [0; 4]));
    // Chosen where it was seen four times as large.
    let area = Some(([32, 0, 16, 16], (80, 40)));
    let part = cut(Seen::Picture(&drawing), Format::Png, area, Some(400)).unwrap().into_rgba8();
    assert_eq!((part.dimensions(), part[(199, 9)].0, part[(200, 9)].0), ((400, 400), [204, 0, 0, 255], [0; 4]));
}

#[test]
fn huge_pictures_are_opened_one_after_the_other() {
    let dir = tempfile::tempdir().unwrap();
    let psd = |name: &str, width: u32, height: u32| {
        let path = dir.path().join(name);
        let start = [b"8BPS\0\x01\0\0\0\0\0\0\0\x03".as_slice(), &height.to_be_bytes(), &width.to_be_bytes(), &[0, 8, 0, 3]];
        std::fs::write(&path, start.concat()).unwrap();
        path
    };
    let most_at_once = |picture: PathBuf| {
        let (turns, now, most) = (Turns::default(), AtomicUsize::new(0), AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..3 {
                        let _turn = turns.wait_for(&picture);
                        most.fetch_max(now.fetch_add(1, SeqCst) + 1, SeqCst);
                        std::thread::sleep(Duration::from_millis(30));
                        now.fetch_sub(1, SeqCst);
                    }
                });
            }
        });
        most.into_inner()
    };
    assert_eq!(most_at_once(psd("夏.psd", 6000, 4000)), 4);
    assert_eq!(most_at_once(psd("ملصق.psb", 8000, 6000)), 2);
    assert_eq!(most_at_once(psd("плакат.psb", 300_000, 300_000)), 1, "larger than what fits, but it gets its turn");
    assert_eq!(most_at_once(dir.path().join("gone.heic")), 4);
}
