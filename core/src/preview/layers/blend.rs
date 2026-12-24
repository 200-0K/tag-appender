//! The ways in which Photoshop mixes the colours of a layer with those below it.

type Colour = [f32; 4];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Blend {
    Normal,
    Dissolve,
    Darken,
    Multiply,
    ColourBurn,
    LinearBurn,
    DarkerColour,
    Lighten,
    Screen,
    ColourDodge,
    LinearDodge,
    LighterColour,
    Overlay,
    SoftLight,
    HardLight,
    VividLight,
    LinearLight,
    PinLight,
    HardMix,
    Difference,
    Exclusion,
    Subtract,
    Divide,
    Hue,
    Saturation,
    Colour,
    Luminosity,
}

impl Blend {
    pub fn from_key(key: &[u8; 4]) -> Option<Self> {
        Some(match key {
            b"norm" => Blend::Normal,
            b"diss" => Blend::Dissolve,
            b"dark" => Blend::Darken,
            b"mul " => Blend::Multiply,
            b"idiv" => Blend::ColourBurn,
            b"lbrn" => Blend::LinearBurn,
            b"dkCl" => Blend::DarkerColour,
            b"lite" => Blend::Lighten,
            b"scrn" => Blend::Screen,
            b"div " => Blend::ColourDodge,
            b"lddg" => Blend::LinearDodge,
            b"lgCl" => Blend::LighterColour,
            b"over" => Blend::Overlay,
            b"sLit" => Blend::SoftLight,
            b"hLit" => Blend::HardLight,
            b"vLit" => Blend::VividLight,
            b"lLit" => Blend::LinearLight,
            b"pLit" => Blend::PinLight,
            b"hMix" => Blend::HardMix,
            b"diff" => Blend::Difference,
            b"smud" => Blend::Exclusion,
            b"fsub" => Blend::Subtract,
            b"fdiv" => Blend::Divide,
            b"hue " => Blend::Hue,
            b"sat " => Blend::Saturation,
            b"colr" => Blend::Colour,
            b"lum " => Blend::Luminosity,
            _ => return None,
        })
    }

    /// Draws a layer onto the rows it covers. `fill` is like the opacity, except in the modes that have a colour
    /// which changes nothing. There, it moves the layer towards that colour instead.
    pub fn draw<'a>(
        self,
        onto: impl Iterator<Item = (&'a mut [Colour], &'a mut [f32])>,
        colours: &[Colour],
        alpha: &[f32],
        wide: usize,
        opacity: f32,
        fill: f32,
    ) {
        let still = match self {
            Blend::ColourBurn | Blend::LinearBurn => Some(1.0),
            Blend::ColourDodge | Blend::LinearDodge | Blend::Difference => Some(0.0),
            Blend::VividLight | Blend::LinearLight => Some(0.5),
            _ => None,
        };
        let (opacity, towards) = match still {
            Some(still) if fill < 1.0 => (opacity, Some(still)),
            _ => (opacity * fill, None),
        };
        let rows = onto.zip(colours.chunks_exact(wide).zip(alpha.chunks_exact(wide)));
        for ((below, below_alpha), (colours, alpha)) in rows {
            let moved: Vec<Colour>;
            let colours = match towards {
                Some(still) => {
                    moved = colours.iter().map(|c| c.map(|v| still + (v - still) * fill)).collect();
                    &moved
                }
                None => colours,
            };
            self.row(below, below_alpha, colours, alpha, opacity);
        }
    }

    fn row(self, below: &mut [Colour], below_alpha: &mut [f32], colours: &[Colour], alpha: &[f32], opacity: f32) {
        // One loop for each mode, so that the choice is not made for every pixel.
        macro_rules! each {
            ($mix:expr) => {
                mix_row(below, below_alpha, colours, alpha, opacity, |b: Colour, s: Colour| {
                    let mix = $mix;
                    [mix(b[0], s[0]), mix(b[1], s[1]), mix(b[2], s[2]), mix(b[3], s[3])]
                })
            };
        }
        macro_rules! whole {
            ($mix:expr) => {
                mix_row(below, below_alpha, colours, alpha, opacity, $mix)
            };
        }
        match self {
            Blend::Normal | Blend::Dissolve => whole!(|_, s| s),
            Blend::Darken => each!(|b: f32, s: f32| b.min(s)),
            Blend::Multiply => each!(|b: f32, s: f32| b * s),
            Blend::ColourBurn => each!(burn),
            Blend::LinearBurn => each!(|b: f32, s: f32| (b + s - 1.0).max(0.0)),
            Blend::DarkerColour => whole!(|b, s| if light(s) < light(b) { s } else { b }),
            Blend::Lighten => each!(|b: f32, s: f32| b.max(s)),
            Blend::Screen => each!(|b: f32, s: f32| b + s - b * s),
            Blend::ColourDodge => each!(dodge),
            Blend::LinearDodge => each!(|b: f32, s: f32| (b + s).min(1.0)),
            Blend::LighterColour => whole!(|b, s| if light(s) > light(b) { s } else { b }),
            Blend::Overlay => each!(|b, s| hard(s, b)),
            Blend::SoftLight => each!(soft),
            Blend::HardLight => each!(hard),
            Blend::VividLight => each!(vivid),
            Blend::LinearLight => each!(|b: f32, s: f32| (b + 2.0 * s - 1.0).clamp(0.0, 1.0)),
            Blend::PinLight => each!(|b: f32, s: f32| if s <= 0.5 { b.min(2.0 * s) } else { b.max(2.0 * s - 1.0) }),
            Blend::HardMix => each!(|b: f32, s: f32| if b + s > 1.0 || (b + s == 1.0 && b > 0.5) { 1.0 } else { 0.0 }),
            Blend::Difference => each!(|b: f32, s: f32| (b - s).abs()),
            Blend::Exclusion => each!(|b: f32, s: f32| b + s - 2.0 * b * s),
            Blend::Subtract => each!(|b: f32, s: f32| (b - s).max(0.0)),
            Blend::Divide => each!(|b: f32, s: f32| if s <= 0.0 {
                if b <= 0.0 {
                    0.0
                } else {
                    1.0
                }
            } else {
                (b / s).min(1.0)
            }),
            Blend::Hue => whole!(|b, s| with_light(with_range(s, range(b)), light(b), b[3])),
            Blend::Saturation => whole!(|b, s| with_light(with_range(b, range(s)), light(b), b[3])),
            Blend::Colour => whole!(|b, s| with_light(s, light(b), b[3])),
            Blend::Luminosity => whole!(|b, s| with_light(b, light(s), s[3])),
        }
    }
}

#[inline(always)]
fn mix_row(
    below: &mut [Colour],
    below_alpha: &mut [f32],
    colours: &[Colour],
    alpha: &[f32],
    opacity: f32,
    mix: impl Fn(Colour, Colour) -> Colour,
) {
    for (((below, below_alpha), colour), alpha) in below.iter_mut().zip(below_alpha).zip(colours).zip(alpha) {
        let own = alpha * opacity;
        if own <= 0.0 {
            continue;
        }
        let under = *below_alpha;
        let all = own + under - own * under;
        let share = own / all;
        let mixed = mix(*below, *colour);
        for at in 0..4 {
            let new = (1.0 - under) * colour[at] + under * mixed[at];
            below[at] += (new - below[at]) * share;
        }
        *below_alpha = all;
    }
}

fn burn(b: f32, s: f32) -> f32 {
    if b >= 1.0 {
        1.0
    } else if s <= 0.0 {
        0.0
    } else {
        1.0 - ((1.0 - b) / s).min(1.0)
    }
}

fn dodge(b: f32, s: f32) -> f32 {
    if b <= 0.0 {
        0.0
    } else if s >= 1.0 {
        1.0
    } else {
        (b / (1.0 - s)).min(1.0)
    }
}

/// Unlike in burn and dodge alone, the extremes of the layer win over those below it.
fn vivid(b: f32, s: f32) -> f32 {
    if s <= 0.0 {
        0.0
    } else if s >= 1.0 {
        1.0
    } else if s <= 0.5 {
        1.0 - ((1.0 - b) / (2.0 * s)).min(1.0)
    } else {
        (b / (2.0 * (1.0 - s))).min(1.0)
    }
}

fn hard(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        2.0 * b * s
    } else {
        1.0 - 2.0 * (1.0 - b) * (1.0 - s)
    }
}

fn soft(b: f32, s: f32) -> f32 {
    if s <= 0.5 {
        2.0 * b * s + b * b * (1.0 - 2.0 * s)
    } else {
        2.0 * b * (1.0 - s) + b.sqrt() * (2.0 * s - 1.0)
    }
}

fn light(c: Colour) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}

fn range(c: Colour) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}

fn with_range(c: Colour, wanted: f32) -> Colour {
    let (low, now) = (c[0].min(c[1]).min(c[2]), range(c));
    if now <= 0.0 {
        return [0.0; 4];
    }
    c.map(|v| (v - low) * wanted / now)
}

/// The same colour with this brightness, moved back into what can be shown.
fn with_light(c: Colour, wanted: f32, fourth: f32) -> Colour {
    let by = wanted - light(c);
    let mut c = c.map(|v| v + by);
    let (low, high) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
    if low < 0.0 {
        c = c.map(|v| wanted + (v - wanted) * wanted / (wanted - low));
    }
    if high > 1.0 {
        c = c.map(|v| wanted + (v - wanted) * (1.0 - wanted) / (high - wanted));
    }
    [c[0], c[1], c[2], fourth]
}
