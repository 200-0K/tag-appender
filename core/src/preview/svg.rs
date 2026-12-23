//! Drawings. The web view knows every feature of SVG, but it stands still while it draws a large one, so those are
//! drawn here.

use super::decode::{check_size, room, Size};
use anyhow::{ensure, Context, Result};
use image::RgbaImage;
use memchr::memmem;
use rayon::prelude::*;
use resvg::tiny_skia::{PixmapMut, PremultipliedColorU8, Transform};
use resvg::usvg::{Font, FontData, FontKey, FontResolver, FontdbResolver, ImageHrefResolver, Options, Resolvers, Tree};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::LazyLock;

/// The web view takes about a tenth of a second for this much.
pub const LARGE: usize = 512 << 10;

/// What the library leaves out without a word: web pages inside of drawings, movement, and some of the styles.
const UNKNOWN: [&str; 6] = ["foreignObject", "animate", "@keyframes", "@font-face", "@import", "var("];

/// Only read when a drawing has text.
static FONTS: LazyLock<FontdbResolver> = LazyLock::new(FontdbResolver::system);

/// Notices text without a font, or with letters that are not in it. The web view is much better at finding another.
#[derive(Default)]
struct Fonts {
    missing: AtomicBool,
}

impl FontResolver for Fonts {
    fn select_font(&self, font: &Font) -> Option<FontKey> {
        let found = FONTS.select_font(font);
        self.missing.fetch_or(found.is_none(), Ordering::Relaxed);
        found
    }

    fn select_fallback(&self, _: char, _: &Font, _: &[FontKey]) -> Option<FontKey> {
        self.missing.store(true, Ordering::Relaxed);
        None
    }

    fn load(&self, key: FontKey) -> Option<FontData> {
        FONTS.load(key)
    }
}

pub struct Drawing(Box<Tree>);

impl Drawing {
    pub fn open(bytes: &[u8]) -> Result<Self> {
        let unknown = UNKNOWN.par_iter().any(|word| memmem::find(bytes, word.as_bytes()).is_some());
        ensure!(!unknown, "This drawing needs the web view.");
        let fonts = Fonts::default();
        let unreadable = AtomicBool::new(false);
        let inside = ImageHrefResolver::default_data_resolver();
        let image_href = ImageHrefResolver {
            resolve_data: Box::new(|mime, data, options, resolvers| {
                let picture = inside(mime, data, options, resolvers);
                unreadable.fetch_or(picture.is_none(), Ordering::Relaxed);
                picture
            }),
            // Like in the web view, a drawing cannot bring in other files.
            resolve_string: Box::new(|_, _, _| None),
        };
        let tree = Tree::from_data(bytes, &Options::default(), &Resolvers { image_href, font: &fonts })?;
        let missing = fonts.missing.into_inner() || unreadable.into_inner();
        ensure!(!missing, "A font or a picture in this drawing is not known here.");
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
        // Every core draws a few strips. Filters such as a blur need what is around, so they keep it whole.
        let strips = if self.0.filters().is_empty() { rayon::current_num_threads() * 4 } else { 1 };
        let rows = (h as usize).div_ceil(strips);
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
