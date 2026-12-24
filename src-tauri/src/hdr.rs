//! Makes the colours of HDR videos fit where there is no HDR, such as in a GIF or a PNG.

use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hdr {
    curve: Curve,
    primaries: Primaries,
}

/// How brightness is stored.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Curve {
    Pq,
    Hlg,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Primaries {
    Bt2020,
    P3,
    Bt709,
}

type Rgb = [f64; 3];

/// The light of white paper, and the brightest light in most videos, in candela per square metre.
const WHITE: f64 = 203.0;
const PEAK: f64 = 1000.0;

/// How many steps the table has for each colour. Between them, the player interpolates.
const STEPS: usize = 33;

impl Hdr {
    /// From the names that mpv has for them. `None` if it is no HDR.
    pub fn of(gamma: &str, primaries: &str) -> Option<Self> {
        let curve = match gamma {
            "pq" => Curve::Pq,
            "hlg" => Curve::Hlg,
            _ => return None,
        };
        let primaries = match primaries {
            "bt.2020" => Primaries::Bt2020,
            "display-p3" => Primaries::P3,
            _ => Primaries::Bt709,
        };
        Some(Hdr { curve, primaries })
    }

    /// Notes for the encoder of a video that stays HDR.
    pub fn note(&self) -> String {
        let curve = match self.curve {
            Curve::Pq => 16,
            Curve::Hlg => 18,
        };
        let primaries = match self.primaries {
            Primaries::Bt2020 => 9,
            Primaries::P3 => 12,
            Primaries::Bt709 => 1,
        };
        format!("color_trc={curve},color_primaries={primaries}")
    }

    /// A table for the filter `lut3d`, from the colours in the video to those of an ordinary picture.
    pub fn table(&self) -> String {
        let mut table = format!("LUT_3D_SIZE {STEPS}\n");
        let step = |n: usize| n as f64 / (STEPS - 1) as f64;
        for at in 0..STEPS.pow(3) {
            let [r, g, b] = self.ordinary([at % STEPS, at / STEPS % STEPS, at / STEPS / STEPS].map(step));
            let _ = writeln!(table, "{r:.5} {g:.5} {b:.5}");
        }
        table
    }

    fn ordinary(&self, stored: Rgb) -> Rgb {
        let light = match self.curve {
            Curve::Pq => stored.map(pq_light),
            Curve::Hlg => {
                let scene = stored.map(hlg_light);
                let luminance = 0.2627 * scene[0] + 0.678 * scene[1] + 0.0593 * scene[2];
                scene.map(|v| v * PEAK * luminance.powf(0.2))
            }
        };
        let [r, g, b] = light.map(|v| v / WHITE);
        let to = |[x, y, z]: Rgb| x * r + y * g + z * b;
        let colour = match self.primaries {
            Primaries::Bt2020 => [[1.6605, -0.5876, -0.0728], [-0.1246, 1.1329, -0.0083], [-0.0182, -0.1006, 1.1187]].map(to),
            Primaries::P3 => [[1.2249, -0.2247, 0.0], [-0.0420, 1.0419, 0.0], [-0.0197, -0.0786, 1.0979]].map(to),
            Primaries::Bt709 => [r, g, b],
        };
        let most = colour.into_iter().fold(0.0, f64::max);
        let less = if most > 0.0 { dimmed(most) / most } else { 0.0 };
        colour.map(|v| srgb((v * less).clamp(0.0, 1.0)))
    }
}

/// Leaves dark and middle tones alone and fits brighter ones below white, as in ITU-R BT.2390.
fn dimmed(light: f64) -> f64 {
    let peak = pq(PEAK);
    let (value, white) = ((pq(light * WHITE) / peak).min(1.0), pq(WHITE) / peak);
    let knee = 1.5 * white - 0.5;
    if value < knee {
        return light;
    }
    let t = (value - knee) / (1.0 - knee);
    let (t2, t3) = (t * t, t * t * t);
    let value = (2.0 * t3 - 3.0 * t2 + 1.0) * knee + (t3 - 2.0 * t2 + t) * (1.0 - knee) + (3.0 * t2 - 2.0 * t3) * white;
    pq_light(value * peak) / WHITE
}

const M1: f64 = 2610.0 / 16384.0;
const M2: f64 = 2523.0 / 32.0;
const C1: f64 = 3424.0 / 4096.0;
const C2: f64 = 2413.0 / 128.0;
const C3: f64 = 2392.0 / 128.0;

fn pq(light: f64) -> f64 {
    let y = (light / 10_000.0).powf(M1);
    ((C1 + C2 * y) / (1.0 + C3 * y)).powf(M2)
}

fn pq_light(value: f64) -> f64 {
    let v = value.powf(1.0 / M2);
    ((v - C1).max(0.0) / (C2 - C3 * v)).powf(1.0 / M1) * 10_000.0
}

fn hlg_light(value: f64) -> f64 {
    const A: f64 = 0.17883277;
    let (b, c) = (1.0 - 4.0 * A, 0.5 - A * (4.0 * A).ln());
    if value <= 0.5 {
        value * value / 3.0
    } else {
        (((value - c) / A).exp() + b) / 12.0
    }
}

fn srgb(light: f64) -> f64 {
    if light <= 0.0031308 {
        light * 12.92
    } else {
        1.055 * light.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hdr_is_noted() {
        assert_eq!(Hdr::of("bt.1886", "bt.709"), None);
        assert_eq!(Hdr::of("hlg", "bt.2020").unwrap().note(), "color_trc=18,color_primaries=9");
        assert_eq!(Hdr::of("pq", "display-p3").unwrap().note(), "color_trc=16,color_primaries=12");
    }

    #[test]
    fn colours_stay_what_they_are() {
        for (gamma, white) in [("hlg", 0.75), ("pq", 0.58)] {
            let hdr = Hdr::of(gamma, "bt.2020").unwrap();
            let seen = |colour: Rgb| hdr.ordinary(colour).map(|v| (v * 255.0).round() as i32);
            assert_eq!(seen([0.0; 3]), [0; 3]);
            let [r, g, b] = seen([white; 3]);
            assert!((220..245).contains(&r) && r.abs_diff(g) < 2 && r.abs_diff(b) < 2, "{gamma}: {r} {g} {b}");
            assert!(seen([1.0; 3]).iter().all(|v| *v > 250), "{gamma}: {:?}", seen([1.0; 3]));
            let [r, g, b] = seen([0.7, 0.0, 0.0]);
            assert!(r > 170 && g < 90 && b < 90, "{gamma}: {r} {g} {b}");
            // More light never looks darker.
            let greys: Vec<i32> = (0..=100).map(|v| seen([v as f64 / 100.0; 3])[0]).collect();
            assert!(greys.is_sorted(), "{gamma}: {greys:?}");
        }
        assert_eq!(Hdr::of("pq", "bt.709").unwrap().table().lines().count(), 1 + STEPS.pow(3));
    }
}
