//! The layers in about the size of the screen, to draw them again at once.

use super::{rows_of, Area, Full, Layers, Pixels, Source, What};
use crate::preview::decode::{shrink, within, Size};
use anyhow::{ensure, Context, Result};
use image::{DynamicImage, RgbaImage};
use rayon::prelude::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;

/// Memory for the smaller copies. Layers that do not fit any more are read from the file each time.
const KEPT: usize = 512 << 20;

#[derive(Debug)]
pub struct OnScreen {
    pub all: Layers,
    /// So many pixels of the file are one here, in both directions.
    scale: i32,
    kept: Vec<OnceLock<Small>>,
    bytes: AtomicUsize,
}

/// The copy of a layer or of the mask of a group.
#[derive(Debug)]
struct Small {
    area: Area,
    colours: Vec<[u8; 4]>,
    alpha: Vec<u8>,
}

fn scale(whole: Size, screen: Size) -> i32 {
    let (w, h) = within(whole, screen);
    (whole.0 / w).min(whole.1 / h).max(1) as i32
}

impl OnScreen {
    pub fn new(all: Layers, screen: Size) -> Self {
        let kept = all.layers.iter().map(|_| OnceLock::new()).collect();
        OnScreen { scale: scale(all.size, screen), kept, bytes: AtomicUsize::new(0), all }
    }

    /// Whether there are enough pixels for a screen of this size.
    pub fn is_enough_for(&self, screen: Size) -> bool {
        self.scale <= scale(self.all.size, screen)
    }

    /// Draws the whole picture.
    pub fn draw(&self, looks: &[u8]) -> Result<RgbaImage> {
        self.prepare(looks, &|| true)?;
        let small = Copies { on: self, full: self.all.full()? };
        let image = self.all.strips(&small, looks, self.small(self.all.whole()))?;
        Ok(self.all.converted(image))
    }

    /// Makes the copies of all layers it takes to draw this, for as long as they are `needed`.
    pub fn prepare(&self, looks: &[u8], needed: &(impl Fn() -> bool + Sync)) -> Result<()> {
        self.keep(&self.all.drawn(looks)?, needed)
    }

    /// A layer by itself, without what is empty around it. Groups and layers outside of the picture have none.
    pub fn little(&self, layer: usize, size: Size, needed: &(impl Fn() -> bool + Sync)) -> Result<Option<RgbaImage>> {
        ensure!(layer < self.kept.len(), "These are not the layers of this file.");
        let Some(area) = self.place(layer).filter(|_| self.all.layers[layer].what != What::Group) else { return Ok(None) };
        self.keep(&[layer], needed)?;
        let made;
        let small = match self.kept[layer].get() {
            Some(small) => small,
            None => {
                made = self.copy(&self.all.full()?, layer, area, needed)?;
                &made
            }
        };
        let pixels = small.colours.iter().zip(&small.alpha);
        let pixels = pixels.flat_map(|(c, a)| self.all.finish(c.map(from_byte), from_byte(*a))).collect();
        let image = RgbaImage::from_raw(area.width() as u32, area.height() as u32, pixels).context("There is no picture.")?;
        let size = within(image.dimensions(), size);
        let image = if size == image.dimensions() { image } else { shrink(DynamicImage::from(image), size).into_rgba8() };
        Ok(Some(self.all.converted(image)))
    }

    /// Where something in the file is on the screen.
    fn small(&self, area: Area) -> Area {
        let (down, up) = (|n: i32| n.div_euclid(self.scale), |n: i32| -(-n).div_euclid(self.scale));
        Area { left: down(area.left), top: down(area.top), right: up(area.right), bottom: up(area.bottom) }
    }

    /// The pixels in the file for an area on the screen.
    fn large(&self, area: Area) -> Option<Area> {
        let k = self.scale;
        let all = Area { left: area.left * k, top: area.top * k, right: area.right * k, bottom: area.bottom * k };
        all.overlap(&self.all.whole())
    }

    /// Where a layer is on the screen. The mask of a group covers all of it.
    fn place(&self, layer: usize) -> Option<Area> {
        let whole = self.all.whole();
        let layer = &self.all.layers[layer];
        match layer.what {
            What::Group => layer.mask.as_ref().map(|_| self.small(whole)),
            _ => layer.area().and_then(|own| own.overlap(&whole)).map(|own| self.small(own)),
        }
    }

    fn keep(&self, layers: &[usize], needed: &(impl Fn() -> bool + Sync)) -> Result<()> {
        let missing = layers.iter().filter(|l| self.kept[**l].get().is_none());
        let mut missing: Vec<_> = missing.filter_map(|l| Some((*l, self.place(*l)?))).collect();
        missing.retain(|(_, area)| {
            let bytes = area.pixels() * 5;
            let fits = self.bytes.fetch_add(bytes, Ordering::Relaxed) + bytes <= KEPT;
            if !fits {
                self.bytes.fetch_sub(bytes, Ordering::Relaxed);
            }
            fits
        });
        if missing.is_empty() {
            return Ok(());
        }
        let full = self.all.full()?;
        self.all.unzip(&full, missing.iter().map(|(layer, _)| *layer))?;
        missing.into_par_iter().try_for_each(|(layer, area)| {
            let made = self.copy(&full, layer, area, needed);
            // Someone else may have made it meanwhile.
            let added = made.map(|made| self.kept[layer].set(made).is_ok());
            if !matches!(added, Ok(true)) {
                self.bytes.fetch_sub(area.pixels() * 5, Ordering::Relaxed);
            }
            added.map(drop)
        })
    }

    fn copy(&self, full: &Full, layer: usize, area: Area, needed: &(impl Fn() -> bool + Sync)) -> Result<Small> {
        let mut small = Small { area, colours: vec![[0; 4]; area.pixels()], alpha: vec![0; area.pixels()] };
        let wide = self.all.layers[layer].area().map_or(0, |own| own.width());
        let rows = (self.all.strip(wide) as i32 / self.scale).max(1);
        let strip = rows as usize * area.width();
        let strips = small.colours.par_chunks_mut(strip).zip(small.alpha.par_chunks_mut(strip)).enumerate();
        strips.try_for_each(|(at, (colours, alpha))| {
            ensure!(needed(), "This picture is no longer needed.");
            let top = area.top + at as i32 * rows;
            let strip = Area { top, bottom: (top + rows).min(area.bottom), ..area };
            let Some(part) = self.average(full, layer, strip)? else { return Ok(()) };
            let wide = part.area.width();
            for (row, places) in rows_of(strip, part.area).enumerate() {
                let from = row * wide..(row + 1) * wide;
                let colours = colours[places.clone()].iter_mut().zip(&part.colours[from.clone()]);
                colours.for_each(|(to, from)| *to = from.map(to_byte));
                alpha[places].iter_mut().zip(&part.alpha[from]).for_each(|(to, from)| *to = to_byte(*from));
            }
            Ok(())
        })?;
        Ok(small)
    }

    /// A part of a layer. Each pixel is the average of those it stands for.
    fn average(&self, full: &Full, layer: usize, area: Area) -> Result<Option<Pixels>> {
        let Some(area) = self.large(area) else { return Ok(None) };
        let own = if self.all.layers[layer].what != What::Picture {
            full.mask(layer, area)?.map(|alpha| Pixels { alpha, ..Pixels::clear(area) })
        } else {
            full.pixels(layer, area)?
        };
        let Some(own) = own else { return Ok(None) };
        Ok(Some(if self.scale == 1 { own } else { self.shrink(&own) }))
    }

    fn shrink(&self, own: &Pixels) -> Pixels {
        let (k, wide) = (self.scale as usize, own.area.width());
        let mut small = Pixels::clear(self.small(own.area));
        let across = small.area.width();
        // The first pixel may stand for more than what is there.
        let first = k - own.area.left as usize % k;
        for (y, (colours, alpha)) in own.colours.chunks_exact(wide).zip(own.alpha.chunks_exact(wide)).enumerate() {
            let row = ((own.area.top as usize + y) / k - small.area.top as usize) * across;
            let mut add = |at: usize, colours: &[[f32; 4]], alpha: &[f32]| {
                let sum = &mut small.colours[row + at];
                for (colour, alpha) in colours.iter().zip(alpha) {
                    (0..4).for_each(|c| sum[c] += colour[c] * alpha);
                }
                small.alpha[row + at] += alpha.iter().sum::<f32>();
            };
            let (head, tail) = (first.min(wide), first.min(wide)..);
            add(0, &colours[..head], &alpha[..head]);
            let rest = colours[tail.clone()].chunks(k).zip(alpha[tail].chunks(k));
            rest.enumerate().for_each(|(at, (colours, alpha))| add(at + 1, colours, alpha));
        }
        // How many pixels of the picture there are for one. Those at the edge stand for fewer.
        let count = |at: i32, all: u32| (all as i32 - at * self.scale).min(self.scale) as f32;
        let rows = small.colours.chunks_exact_mut(across).zip(small.alpha.chunks_exact_mut(across));
        for (y, (colours, alpha)) in (small.area.top..).zip(rows) {
            let high = count(y, self.all.size.1);
            for (x, (colour, alpha)) in (small.area.left..).zip(colours.iter_mut().zip(alpha)) {
                if *alpha > 0.0 {
                    *colour = colour.map(|c| c / *alpha);
                    *alpha /= high * count(x, self.all.size.0);
                }
            }
        }
        small
    }
}

/// Takes the copies where there are some.
struct Copies<'a> {
    on: &'a OnScreen,
    full: Full<'a>,
}

impl Source for Copies<'_> {
    fn pixels(&self, layer: usize, area: Area) -> Result<Option<Pixels>> {
        let Some(small) = self.on.kept[layer].get() else { return self.on.average(&self.full, layer, area) };
        let Some(area) = small.area.overlap(&area) else { return Ok(None) };
        let mut part = Pixels { area, colours: Vec::with_capacity(area.pixels()), alpha: small.alpha_in(area) };
        for places in rows_of(small.area, area) {
            part.colours.extend(small.colours[places].iter().map(|c| c.map(from_byte)));
        }
        Ok(Some(part))
    }

    fn mask(&self, layer: usize, area: Area) -> Result<Option<Vec<f32>>> {
        if self.on.all.layers[layer].mask.is_none() {
            return Ok(None);
        }
        match self.on.kept[layer].get() {
            Some(small) => Ok(Some(small.alpha_in(area))),
            None => Ok(self.on.average(&self.full, layer, area)?.map(|mask| mask.alpha)),
        }
    }
}

impl Small {
    fn alpha_in(&self, area: Area) -> Vec<f32> {
        rows_of(self.area, area).flat_map(|places| self.alpha[places].iter().map(|a| from_byte(*a))).collect()
    }
}

fn from_byte(value: u8) -> f32 {
    value as f32 / 255.0
}

fn to_byte(value: f32) -> u8 {
    (value * 255.0 + 0.5) as u8
}
