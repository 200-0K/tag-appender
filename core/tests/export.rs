//! Pictures that are written to new files.

use image::{DynamicImage, GrayImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use std::io::Cursor;
use std::path::PathBuf;
use tag_core::export::{Format, Seen};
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
    let mut out = vec![];
    seen.write(format, &mut out, &|_, _| Ok(())).unwrap();
    let kind = image::guess_format(&out).unwrap();
    assert_eq!(kind, if format == Format::Png { ImageFormat::Png } else { ImageFormat::Jpeg });
    image::load_from_memory(&out).unwrap()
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
    Seen::Picture(&picture).write(Format::Png, &mut out, &progress).unwrap();
    assert_eq!(*told.borrow(), [(0, 450), (419, 450), (450, 450)]);
    assert!(image::load_from_memory(&out).unwrap().into_rgb8() == large);
    assert!(Seen::Picture(&picture).pixels(&|_, _| Ok(())).unwrap() == DynamicImage::from(large).into_rgba8());

    let stop = |done, _| if done > 0 { anyhow::bail!("stopped") } else { Ok(()) };
    assert_eq!(Seen::Picture(&picture).write(Format::Jpg, &mut vec![], &stop).unwrap_err().to_string(), "stopped");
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
    let error = Seen::Picture(&wide).write(Format::Jpg, &mut vec![], &|_, _| Ok(())).unwrap_err();
    assert_eq!(error.to_string(), "This picture is too large for a JPG. A PNG can hold it.");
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
