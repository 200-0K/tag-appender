//! Drawings. The web view knows every feature of SVG, but it stands still while it draws a large one, so those are
//! drawn here.

use super::decode::{check_size, room, Size};
use anyhow::{ensure, Context, Result};
use image::RgbaImage;
use rayon::prelude::*;
use resvg::tiny_skia::{PixmapMut, PremultipliedColorU8, Transform};
use resvg::usvg::fontdb::{Database, Family, Query};
use resvg::usvg::roxmltree::{Document, Node, ParsingOptions};
use resvg::usvg::{Font, FontData, FontFamily, FontKey, FontResolver, FontdbResolver, Options, Resolvers, Tree};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};

/// The web view takes about a tenth of a second for this much.
pub const LARGE: usize = 512 << 10;

const SVG: &str = "http://www.w3.org/2000/svg";

/// Every level of a drawing takes some of the limited stack.
const DEEPEST: usize = 50;

/// Whether a drawing only has what the library knows, as it leaves out everything else without a word. Nothing in here
/// can lead to an endless chain either, as masks and patterns can.
fn is_plain(drawing: &Document) -> bool {
    let new_styles =
        |style: &str| ["@", "calc(", "clip-path", "filter", "transform", "var("].iter().any(|word| style.contains(word));
    let known = |node: Node| {
        let clips = || node.ancestors().any(|n| n.has_tag_name((SVG, "clipPath")));
        match node.tag_name().name() {
            "a" | "circle" | "clipPath" | "defs" | "desc" | "ellipse" | "g" | "line" | "linearGradient" | "metadata" | "path"
            | "polygon" | "polyline" | "radialGradient" | "rect" | "stop" | "svg" | "symbol" | "text" | "title" | "tspan" => {
                !node.has_attribute("clip-path") || !clips()
            }
            "use" => !clips(),
            "style" => !node.text().is_some_and(new_styles),
            _ => false,
        }
    };
    drawing.root_element().descendants().filter(Node::is_element).all(|node| {
        node.ancestors().nth(DEEPEST).is_none()
            // Programs keep notes of their own in drawings, which are not shown.
            && (node.tag_name().namespace() != Some(SVG) || known(node))
            && !node.has_attribute("filter")
            && !node.attribute("style").is_some_and(new_styles)
            && !node.attributes().any(|a| a.value().contains("var("))
    })
}

/// Only read when a drawing has text.
static FONTS: LazyLock<Arc<Database>> = LazyLock::new(|| {
    let mut fonts = Database::new();
    fonts.load_system_fonts();
    fonts.into()
});

/// Notices text in a font that is not installed, or with letters that are not in it. The web view is much better at
/// finding another one.
struct Fonts {
    installed: FontdbResolver,
    missing: AtomicBool,
}

impl Fonts {
    fn new() -> Self {
        Fonts { installed: FontdbResolver::new(|| FONTS.clone()), missing: AtomicBool::new(false) }
    }
}

impl FontResolver for Fonts {
    fn select_font(&self, font: &Font) -> Option<FontKey> {
        let families = font.families().iter().map(|family| match family {
            FontFamily::Serif => Family::Serif,
            FontFamily::SansSerif => Family::SansSerif,
            FontFamily::Cursive => Family::Cursive,
            FontFamily::Fantasy => Family::Fantasy,
            FontFamily::Monospace => Family::Monospace,
            FontFamily::Named(name) => Family::Name(name),
        });
        let query = Query { families: &families.collect::<Vec<_>>(), ..Default::default() };
        self.missing.fetch_or(FONTS.query(&query).is_none(), Ordering::Relaxed);
        self.installed.select_font(font)
    }

    fn select_fallback(&self, _: char, _: &Font, _: &[FontKey]) -> Option<FontKey> {
        self.missing.store(true, Ordering::Relaxed);
        None
    }

    fn load(&self, key: FontKey) -> Option<FontData> {
        self.installed.load(key)
    }
}

pub struct Drawing(Box<Tree>);

impl Drawing {
    pub fn open(bytes: &[u8]) -> Result<Self> {
        let known = ParsingOptions { allow_dtd: true, ..Default::default() };
        let document = Document::parse_with_options(str::from_utf8(bytes)?, known)?;
        ensure!(is_plain(&document), "This drawing needs the web view.");
        let (fonts, options) = (Fonts::new(), Options { max_depth: DEEPEST as u32, ..Default::default() });
        let tree = Tree::from_xmltree(&document, &options, &Resolvers { font: &fonts, ..Default::default() })?;
        ensure!(!fonts.missing.into_inner(), "Another font is needed.");
        let drawing = Drawing(tree.into());
        check_size(drawing.size())?;
        Ok(drawing)
    }

    pub fn size(&self) -> Size {
        let size = self.0.size().to_int_size();
        (size.width(), size.height())
    }

    pub fn whole(&self, size: Size) -> Result<RgbaImage> {
        self.draw(size.0 as f32 / self.0.size().width(), (0, 0), size)
    }

    /// The part that starts at `at` once everything is scaled.
    pub fn draw(&self, scale: f32, (left, top): Size, (w, h): Size) -> Result<RgbaImage> {
        let row = w as usize * 4;
        let mut pixels = room(row * h as usize)?;
        // Every core draws a few strips.
        let rows = (h as usize).div_ceil(rayon::current_num_threads() * 4);
        pixels.par_chunks_mut(row * rows).enumerate().try_for_each(|(i, strip)| {
            let high = (strip.len() / row) as u32;
            let mut target = PixmapMut::from_bytes(strip, w, high).context("There is nothing to draw on.")?;
            let place = Transform::from_row(scale, 0.0, 0.0, scale, -(left as f32), -((top as usize + i * rows) as f32));
            resvg::render(&self.0, place, &mut target);
            for pixel in strip.as_chunks_mut::<4>().0 {
                let [r, g, b, a] = *pixel;
                if let Some(c) = PremultipliedColorU8::from_rgba(r, g, b, a).map(|c| c.demultiply()) {
                    *pixel = [c.red(), c.green(), c.blue(), a];
                }
            }
            anyhow::Ok(())
        })?;
        RgbaImage::from_raw(w, h, pixels).context("There is nothing to draw on.")
    }
}
