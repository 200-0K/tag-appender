//! Photoshop files made here, with one colour for each layer.

use std::path::PathBuf;
use tag_core::preview::layers::{Area, Layers, Look, What};
use tempfile::TempDir;

const RED: [u8; 4] = [255, 0, 0, 255];
const GREY: [u8; 4] = [128, 128, 128, 255];
const WHITE: [u8; 4] = [255; 4];
const WIDE: i32 = 8;
const HIGH: i32 = 4;
const ALL: Area = Area { left: 0, top: 0, right: WIDE, bottom: HIGH };
const LEFT: Area = Area { right: 4, ..ALL };

struct Made {
    name: &'static str,
    area: Area,
    colour: [u8; 4],
    blend: &'static [u8; 4],
    opacity: u8,
    hidden: bool,
    clipped: bool,
    /// Where the mask is white. It is black elsewhere.
    mask: Option<Area>,
    blocks: Vec<(&'static [u8; 4], Vec<u8>)>,
}

fn layer(name: &'static str, area: Area, colour: [u8; 4]) -> Made {
    Made { name, area, colour, blend: b"norm", opacity: 255, hidden: false, clipped: false, mask: None, blocks: vec![] }
}

/// The layers of a group come between its end and its beginning, which has its name.
fn end() -> Made {
    Made { blocks: vec![(b"lsct", vec![0, 0, 0, 3])], ..layer("end", Area::default(), WHITE) }
}

fn group(name: &'static str, blend: &'static [u8; 4]) -> Made {
    let about = [&[0, 0, 0, 1], b"8BIM".as_slice(), blend].concat();
    Made { blocks: vec![(b"lsct", about)], ..layer(name, Area::default(), WHITE) }
}

fn section(out: &mut Vec<u8>, size: usize, data: &[u8]) {
    out.extend(&(data.len() as u64).to_be_bytes()[8 - size..]);
    out.extend(data);
}

fn side(area: Area) -> Vec<u8> {
    [area.top, area.left, area.bottom, area.right].iter().flat_map(|n| n.to_be_bytes()).collect()
}

/// One value everywhere, packed row by row.
fn channel(area: Area, value: u8, deep: bool, big: bool) -> Vec<u8> {
    let (wide, high) = ((area.right - area.left) as usize * if deep { 2 } else { 1 }, (area.bottom - area.top) as usize);
    let mut out = vec![0, u8::from(wide > 0)];
    for _ in 0..high {
        out.extend(if big { &[0, 0, 0, 2][..] } else { &[0, 2] });
    }
    (0..high).for_each(|_| out.extend([(1 - wide as i64) as u8, value]));
    out
}

fn photoshop(layers: &[Made], deep: bool, big: bool) -> Vec<u8> {
    let word = if big { 8 } else { 4 };
    let mut about = (layers.len() as u16).to_be_bytes().to_vec();
    let mut pixels: Vec<u8> = vec![];
    for l in layers {
        about.extend(side(l.area));
        let mut channels: Vec<(i16, Vec<u8>)> =
            [(-1, 3), (0, 0), (1, 1), (2, 2)].map(|(id, at)| (id, channel(l.area, l.colour[at], deep, big))).into();
        channels.extend(l.mask.map(|m| (-2, channel(m, 255, deep, big))));
        about.extend((channels.len() as u16).to_be_bytes());
        for (id, data) in &channels {
            about.extend(id.to_be_bytes());
            about.extend(&(data.len() as u64).to_be_bytes()[8 - word..]);
            pixels.extend(data);
        }
        about.extend(b"8BIM");
        about.extend(l.blend);
        about.extend([l.opacity, u8::from(l.clipped), if l.hidden { 2 } else { 0 }, 0]);
        let mut extra = vec![];
        section(&mut extra, 4, &l.mask.map_or(vec![], |m| [side(m), vec![0; 4]].concat()));
        section(&mut extra, 4, &[]);
        extra.extend([1, b'?', 0, 0]);
        let letters: Vec<u16> = l.name.encode_utf16().collect();
        let name =
            [(letters.len() as u32).to_be_bytes().to_vec(), letters.iter().flat_map(|c| c.to_be_bytes()).collect()].concat();
        for (key, data) in [(b"luni", name)].iter().map(|(k, d)| (*k, d)).chain(l.blocks.iter().map(|(k, d)| (*k, d))) {
            extra.extend(b"8BIM");
            extra.extend(key);
            section(&mut extra, 4, data);
        }
        section(&mut about, 4, &extra);
    }
    about.extend(pixels);
    about.resize(about.len().next_multiple_of(4), 0);

    let mut file = b"8BPS".to_vec();
    file.extend([0, if big { 2 } else { 1 }, 0, 0, 0, 0, 0, 0, 0, 3]);
    file.extend((HIGH as u32).to_be_bytes());
    file.extend((WIDE as u32).to_be_bytes());
    file.extend([0, if deep { 16 } else { 8 }, 0, 3]);
    section(&mut file, 4, &[]);
    section(&mut file, 4, &[]);
    let mut all = vec![];
    if deep {
        section(&mut all, word, &[]);
        section(&mut all, 4, &[]);
        all.extend(b"8BIMLr16");
        section(&mut all, word, &about);
    } else {
        section(&mut all, word, &about);
    }
    section(&mut file, word, &all);
    file
}

struct File {
    _dir: TempDir,
    path: PathBuf,
}

fn file(content: &[u8]) -> File {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.psd");
    std::fs::write(&path, content).unwrap();
    File { _dir: dir, path }
}

fn open(layers: &[Made]) -> (File, Layers) {
    let file = file(&photoshop(layers, false, false));
    let layers = Layers::open(&file.path).unwrap();
    (file, layers)
}

/// The colours on the left and on the right.
fn drawn(layers: &Layers, looks: &[Look]) -> [[u8; 4]; 2] {
    let image = layers.draw(looks, ALL).unwrap();
    [image.get_pixel(1, 1).0, image.get_pixel(6, 2).0]
}

#[test]
fn layers_can_be_hidden_shown_and_made_fainter() {
    let hidden = Made { hidden: true, ..layer("hidden", ALL, GREY) };
    let (_file, layers) = open(&[layer("white", ALL, WHITE), layer("red", LEFT, RED), hidden]);
    let mut looks = layers.looks();
    assert_eq!(drawn(&layers, &looks), [RED, WHITE]);
    looks[2].visible = true;
    assert_eq!(drawn(&layers, &looks), [GREY, GREY]);
    looks[2].visible = false;
    looks[1].opacity = 51;
    assert_eq!(drawn(&layers, &looks), [[255, 204, 204, 255], WHITE]);
    looks[0].visible = false;
    assert_eq!(drawn(&layers, &looks), [[255, 0, 0, 51], [0; 4]], "nothing below is transparent");
    assert!(layers.draw(&looks[1..], ALL).is_err());
}

#[test]
fn a_part_has_the_same_pixels() {
    let (_file, layers) = open(&[layer("red", LEFT, RED)]);
    let part = layers.draw(&layers.looks(), Area { left: 3, top: 1, right: 100, bottom: 3 }).unwrap();
    assert_eq!(part.dimensions(), (5, 2));
    assert_eq!((part.get_pixel(0, 0).0, part.get_pixel(1, 1).0), (RED, [0; 4]));
    assert!(layers.draw(&layers.looks(), Area { left: 100, top: 0, right: 200, bottom: 4 }).is_err());
}

#[test]
fn colours_mix_like_in_photoshop() {
    let mixed = |blend, colour| {
        let (_file, layers) = open(&[layer("below", ALL, GREY), Made { blend, ..layer("above", LEFT, colour) }]);
        let [left, right] = drawn(&layers, &layers.looks());
        assert_eq!(right, GREY);
        assert_eq!(layers.layers[1].inexact, None);
        [left[0], left[1]]
    };
    assert_eq!(mixed(b"mul ", RED), [128, 0]);
    assert_eq!(mixed(b"scrn", RED), [255, 128]);
    assert_eq!(mixed(b"diff", RED), [127, 128]);
    assert_eq!(mixed(b"lddg", [51, 0, 0, 255]), [179, 128]);
    assert_eq!(mixed(b"div ", [127, 0, 0, 255]), [255, 128]);
}

#[test]
fn groups_masks_and_clipped_layers() {
    // The group hides, fades and masks everything in it.
    let mask = Some(LEFT);
    let (_file, layers) =
        open(&[layer("white", ALL, WHITE), end(), layer("red", ALL, RED), Made { mask, ..group("both", b"pass") }]);
    let names: Vec<_> = layers.layers.iter().map(|l| (l.name.as_str(), l.what)).collect();
    assert_eq!(names, [("white", What::Picture), ("red", What::Picture), ("both", What::Group)]);
    assert_eq!((layers.roots.clone(), layers.layers[2].children.clone()), (vec![0, 2], vec![1]));
    let mut looks = layers.looks();
    assert_eq!(drawn(&layers, &looks), [RED, WHITE]);
    looks[2].opacity = 51;
    assert_eq!(drawn(&layers, &looks), [[255, 204, 204, 255], WHITE]);
    looks[2].visible = false;
    assert_eq!(drawn(&layers, &looks), [WHITE, WHITE]);

    // In a group of its own, a layer only mixes with the others in the group.
    for (blend, seen) in [(b"norm", RED), (b"pass", [128, 0, 0, 255])] {
        let inside = Made { blend: b"mul ", ..layer("red", ALL, RED) };
        let (_file, layers) = open(&[layer("grey", ALL, GREY), end(), inside, group("g", blend)]);
        assert_eq!(drawn(&layers, &layers.looks()), [seen; 2]);
    }

    let clipped = Made { clipped: true, ..layer("clipped", ALL, RED) };
    let (_file, layers) = open(&[layer("white", ALL, WHITE), layer("base", LEFT, GREY), clipped]);
    let mut looks = layers.looks();
    assert_eq!(drawn(&layers, &looks), [RED, WHITE], "it only shows where the one below does");
    looks[1].visible = false;
    assert_eq!(drawn(&layers, &looks), [WHITE, WHITE], "and goes away with it");
}

#[test]
fn large_and_deep_files_have_their_layers_elsewhere() {
    for (deep, big) in [(false, true), (true, false), (true, true)] {
        let file = file(&photoshop(&[layer("white", ALL, WHITE), layer("red", LEFT, RED)], deep, big));
        let layers = Layers::open(&file.path).unwrap();
        assert_eq!(drawn(&layers, &layers.looks()), [RED, WHITE], "deep {deep}, big {big}");
    }
}

#[test]
fn names_can_be_in_any_language() {
    let names = ["空の背景", "خلفية", "Ébauche 🙂", "Фон"];
    let (_file, layers) = open(&names.map(|name| layer(name, ALL, RED)));
    assert_eq!(layers.layers.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), names);
}

#[test]
fn what_cannot_be_drawn_is_said() {
    let with = |key, data: &[u8]| {
        let (_file, layers) = open(&[Made { blocks: vec![(key, data.to_vec())], ..layer("a", ALL, RED) }]);
        (layers.layers[0].what, layers.layers[0].inexact)
    };
    assert_eq!(with(b"levl", &[0; 4]), (What::Adjustment, Some("Adjustment")));
    assert_eq!(with(b"lfx2", b"....enabbool\x01..."), (What::Picture, Some("Effects")));
    assert_eq!(with(b"lfx2", b"....enabbool\x00..."), (What::Picture, None), "they are switched off");
    assert_eq!(with(b"iOpa", &[255, 0, 0, 0]), (What::Picture, None));
}

#[test]
fn damaged_files_give_an_error_instead_of_a_crash() {
    let mask = Some(LEFT);
    let made = [layer("white", ALL, WHITE), end(), Made { mask, ..layer("red", LEFT, RED) }, group("g", b"norm")];
    for (deep, big) in [(false, false), (true, true)] {
        let whole = photoshop(&made, deep, big);
        let tried = |content: &[u8]| {
            let file = file(content);
            Layers::open(&file.path).and_then(|l| l.draw(&l.looks(), ALL)).is_ok()
        };
        assert!(tried(&whole));
        for cut in (0..whole.len() - 8).step_by(3) {
            tried(&whole[..cut]);
        }
        for at in 0..whole.len() {
            let mut changed = whole.clone();
            changed[at] ^= 0xff;
            tried(&changed);
        }
    }
}
