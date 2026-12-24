//! The night sky with its ring of moonlight behind thin cloud, as on Hale's wallpaper, for screens that
//! stand in front of the desktop.
//!
//! It is calculated while it is drawn. Away from the ring everything is so soft that a coarse grid is
//! enough; only near the ring each pixel is worked out. That needs half a megabyte instead of a picture
//! of eight or thirty. The formulas are those of `sky/night.go` in the brand repository, which also
//! explains them.

use crate::{
    picture::Picture,
    tokens::{Color, SKY_COOL_GLOW, SKY_CREST, SKY_HAZE, SKY_WARM_EDGE},
};
use std::cell::RefCell;

/// Where the ring stands on a screen of 1920 by 1080, and its radius. The clouds are fixed to it.
const PLACE: (f64, f64, f64) = (1180.0, 700.0, 600.0);
/// Units between two points of the grid; a unit is a pixel on a screen 1080 high.
const CELL: f64 = 4.0;
/// How far from the ring, inwards and outwards, pixels are worked out one by one.
const BAND: (f32, f32) = (-30.0, 48.0);

/// The sky for a screen of this size, in pixels.
pub fn night_sky(width: u32, height: u32) -> Picture {
    let sky = Sky::new(width, height);
    Picture::painted(width, height, move |x, y, row| sky.row(x, y, row))
}

/// The middle of the ring and its radius on a screen of this size.
pub fn moon(width: f32, height: f32) -> (f32, f32, f32) {
    let v = View::new(f64::from(width), f64::from(height));
    (v.cx as f32, v.cy as f32, (PLACE.2 * v.unit) as f32)
}

/// The average colours of the plain night sky at its upper and lower edge, 0 to 255: between them runs the
/// even gradient behind the boot screen.
pub fn night_edges() -> [[f32; 3]; 2] {
    let (view, near) = (View::new(96.0, 54.0), Near::new());
    [0.5, 53.5].map(|y| {
        let mut sum = [0.0; 3];
        for x in 0..96 {
            let (dx, dy) = ((f64::from(x) + 0.5 - view.cx) / view.unit, (y - view.cy) / view.unit);
            let base = plain((y / view.h) as f32, veil(PLACE.0 + dx, PLACE.1 + dy) as f32);
            for (s, haze) in sum.iter_mut().zip(near.haze) {
                *s += near.srgb.at(base * haze) / 96.0;
            }
        }
        sum
    })
}

struct View {
    cx: f64,
    cy: f64,
    unit: f64,
    h: f64,
}

impl View {
    /// The ring stands right of the middle and goes below the lower edge, like a moon that has just
    /// risen; on upright screens it is as wide as the screen.
    fn new(w: f64, h: f64) -> Self {
        if h > w {
            let unit = 0.47 * w / PLACE.2;
            return Self { cx: 0.54 * w, cy: h - 0.74 * PLACE.2 * unit, unit, h };
        }
        Self { cx: w * PLACE.0 / 1920.0, cy: h * PLACE.1 / 1080.0, unit: h / 1080.0, h }
    }
}

struct Sky {
    view: View,
    columns: usize,
    /// Pixels between two points of the grid.
    step: f32,
    cloud: Vec<f32>,
    /// The finished colour at every point, 0 to 255.
    tone: Vec<[f32; 3]>,
    near: Near,
    line: RefCell<Vec<[f32; 3]>>,
}

/// Curves that only depend on the distance from the ring, and what else a pixel near it needs.
struct Near {
    warm: [f32; 3],
    crest: [f32; 3],
    cool: [f32; 3],
    haze: [f32; 3],
    glow: Curve,
    inside: Curve,
    edge: Curve,
    srgb: Curve,
}

/// A function as a table with straight lines in between.
struct Curve {
    from: f32,
    per: f32,
    values: Vec<f32>,
}

impl Curve {
    fn new(from: f64, to: f64, points: usize, f: impl Fn(f64) -> f64) -> Self {
        let step = (to - from) / (points - 1) as f64;
        let values = (0..points).map(|i| f(from + step * i as f64) as f32).collect();
        Self { from: from as f32, per: (1.0 / step) as f32, values }
    }

    #[inline]
    fn at(&self, x: f32) -> f32 {
        let t = ((x - self.from) * self.per).clamp(0.0, (self.values.len() - 1) as f32 - 0.001);
        let i = t as usize;
        let (a, b) = (self.values[i], self.values[i + 1]);
        a + (b - a) * (t - i as f32)
    }
}

impl Sky {
    fn new(width: u32, height: u32) -> Self {
        let view = View::new(width.max(1).into(), height.max(1).into());
        let step = CELL * view.unit;
        let columns = (f64::from(width) / step).ceil() as usize + 2;
        let rows = (f64::from(height) / step).ceil() as usize + 2;
        let near = Near::new();
        let mut cloud = Vec::with_capacity(columns * rows);
        let mut tone = Vec::with_capacity(columns * rows);
        for j in 0..rows {
            for i in 0..columns {
                let (x, y) = (i as f64 * step, j as f64 * step);
                let (dx, dy) = ((x - view.cx) / view.unit, (y - view.cy) / view.unit);
                let c = veil(PLACE.0 + dx, PLACE.1 + dy) as f32;
                cloud.push(c);
                tone.push(near.exact(dx as f32, dy as f32, (y / view.h) as f32, c));
            }
        }
        Self { view, columns, step: step as f32, cloud, tone, near, line: RefCell::default() }
    }

    /// Fills `row` with the pixels of row `y`, from column `x` on.
    fn row(&self, x: u32, y: u32, row: &mut [u32]) {
        let (first, top, y) = (x as usize, y as usize, y as f32 + 0.5);
        let v = y / self.step;
        let (j, fv) = (v as usize, v.fract());
        let above = j * self.columns;
        let from = (first as f32 / self.step) as usize;
        let to = (((first + row.len()) as f32 / self.step) as usize + 2).min(self.columns);
        let mut line = self.line.borrow_mut();
        line.clear();
        line.extend((from..to).map(|i| {
            let (a, b) = (self.tone[above + i], self.tone[above + self.columns + i]);
            std::array::from_fn(|k| a[k] + (b[k] - a[k]) * fv)
        }));

        let unit = self.view.unit as f32;
        let dy = (y - self.view.cy as f32) / unit;
        let r = PLACE.2 as f32;
        // Half the width of the circles that bound the band, in this row.
        let half = |r: f32| (r * r - dy * dy).max(0.0).sqrt();
        let (inner, outer) = (half(r + BAND.0), half(r + BAND.1));
        for (i, p) in row.iter_mut().enumerate() {
            let at = (first + i) as f32 + 0.5;
            let u = at / self.step;
            let column = u as usize;
            let fu = u - column as f32;
            let dx = (at - self.view.cx as f32) / unit;
            let far = dx.abs();
            let color = if far >= inner && far <= outer {
                let c = |row: usize| {
                    let a = self.cloud[row + column];
                    a + (self.cloud[row + column + 1] - a) * fu
                };
                let (up, down) = (c(above), c(above + self.columns));
                self.near.exact(dx, dy, y / self.view.h as f32, up + (down - up) * fv)
            } else {
                let (a, b) = (line[column - from], line[column - from + 1]);
                std::array::from_fn(|k| a[k] + (b[k] - a[k]) * fu)
            };
            *p = dithered(color, first + i, top);
        }
    }
}

impl Near {
    fn new() -> Self {
        let inside = |out: f64| 1.0 - 0.19 * (out / 230.0).exp() * (1.0 - step(-2.0, 2.0, out));
        let glow = |out: f64| {
            if out < 0.0 {
                0.017 * (out / 9.0).exp() + 0.0022 * (out / 130.0).exp()
            } else {
                0.024 * (-out / 22.0).exp() + 0.0085 * (-out / 90.0).exp() + 0.0032 * (-out / 320.0).exp()
            }
        };
        Self {
            warm: tint(SKY_WARM_EDGE),
            crest: tint(SKY_CREST),
            cool: tint(SKY_COOL_GLOW),
            haze: tint(SKY_HAZE),
            glow: Curve::new(-600.0, 2400.0, 24_001, glow),
            inside: Curve::new(-600.0, 0.0, 2401, inside),
            edge: Curve::new(0.0, 12.0, 1025, |t| (-t.powf(1.25)).exp()),
            srgb: Curve::new(0.0, 1.0, 16_385, |v| {
                255.0 * if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
            }),
        }
    }

    /// The colour at a distance from the middle of the ring, with `horizon` from 0 at the top of the
    /// screen to 1 at the bottom and cloud from 0 to 1.
    fn exact(&self, dx: f32, dy: f32, horizon: f32, c: f32) -> [f32; 3] {
        let mut base = plain(horizon, c);
        let d = (dx * dx + dy * dy).sqrt();
        let out = d - PLACE.2 as f32;
        if out < 0.0 {
            base *= self.inside.at(out);
            base += 0.0043 * (-(d * d) / 96_000.0).exp() * (0.35 + 0.9 * c);
        }
        // The cosine of the angle to where the ring is brightest, up and to the left.
        let (sin, cos) = 2f32.sin_cos();
        let facing = 0.5 + 0.5 * if d > 0.0 { (dx * cos - dy * sin) / d } else { 1.0 };
        let haze = 0.15 + 0.85 * soft(1.03, 0.60, horizon);
        let light = ((0.070 + 0.31 * facing * facing) * (0.42 + 0.98 * c) + 0.05 * c) * haze;
        let line = if out < 0.0 {
            (-(out * out) / (1.05 * 1.05)).exp()
        } else {
            let crisp = 0.75 + 0.9 * (1.0 - c);
            0.80 * self.edge.at(out / (1.5 * (2.0 - crisp * 0.7))) + 0.20 * (-out / 9.0).exp()
        };
        let (line, glow) = (light * line, light * self.glow.at(out) * (0.45 + 1.1 * c));
        let (k, m) = (soft(-1.6, 2.6, out), soft(4.0, 90.0, out));
        std::array::from_fn(|i| {
            let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
            let l = base * self.haze[i]
                + line * mix(self.warm[i], self.crest[i], k)
                + glow * mix(self.crest[i], self.cool[i], m);
            self.srgb.at(l)
        })
    }
}

/// A colour from 0 to 255 as a solid pixel. Rounding against fine noise hides the steps of eight bits, which
/// would be visible as stripes in a dark and even sky.
pub fn dithered(color: [f32; 3], x: usize, y: usize) -> u32 {
    // The numbers are positive and small, and this is much faster than `fract`.
    let rest = |v: f32| v - (v as i32) as f32;
    let noise = rest(52.982_918 * rest(0.067_110_56 * (x as f32 + 0.5) + 0.005_837_15 * (y as f32 + 0.5)));
    let part = |v: f32| (v + noise).clamp(0.0, 255.0) as u32;
    0xFF00_0000 | part(color[0]) << 16 | part(color[1]) << 8 | part(color[2])
}

/// How light the sky is without the ring, in the same terms as [`Near::exact`].
fn plain(horizon: f32, c: f32) -> f32 {
    0.0118 + 0.0036 * horizon * horizon + 0.0046 * c * (0.55 + 0.45 * horizon)
}

/// The thin veil that makes ring, glow and sky uneven together, 0 to 1.
fn veil(x: f64, y: f64) -> f64 {
    let (sin, cos) = (-0.34f64).sin_cos();
    let wx = layers(x / 620.0 + 3.1, y / 620.0 + 7.7, 2) - 0.5;
    let wy = layers(x / 540.0 + 21.4, y / 540.0 + 2.2, 2) - 0.5;
    let (u, v) = (x * cos + y * sin + wx * 340.0, -x * sin + y * cos + wy * 190.0);
    let sum = 0.66 * layers(u / 980.0 + 5.3, v / 230.0 + 1.9, 4) + 0.34 * layers(u / 520.0 + 40.2, v / 74.0 + 13.3, 3);
    step(0.33, 0.68, sum)
}

/// Layers of noise, each finer and weaker than the one before.
fn layers(mut x: f64, mut y: f64, n: u32) -> f64 {
    let (mut sum, mut weight, mut total) = (0.0, 0.5, 0.0);
    for _ in 0..n {
        sum += weight * noise(x, y);
        total += weight;
        weight *= 0.5;
        (x, y) = (x * 2.03 + 17.1, y * 2.03 + 9.7);
    }
    sum / total
}

fn noise(x: f64, y: f64) -> f64 {
    let quintic = |f: f64| f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let (i, j) = (x.floor(), y.floor());
    let (f, g) = (quintic(x - i), quintic(y - j));
    let (n, m) = (i as i32, j as i32);
    let (a, b, c, d) = (hash(n, m), hash(n + 1, m), hash(n, m + 1), hash(n + 1, m + 1));
    a + (b - a) * f + (c - a) * g + (a - b - c + d) * f * g
}

/// A random-looking number from 0 to 1 for two integers, always the same one.
fn hash(i: i32, j: i32) -> f64 {
    let h = (i as u32).wrapping_mul(374_761_393).wrapping_add((j as u32).wrapping_mul(668_265_263));
    let h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    f64::from(h ^ (h >> 16)) / 4_294_967_296.0
}

/// Rises smoothly from 0 at `a` to 1 at `b`; `a` may be the larger one.
fn step(a: f64, b: f64, x: f64) -> f64 {
    let x = ((x - a) / (b - a)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn soft(a: f32, b: f32, x: f32) -> f32 {
    let x = ((x - a) / (b - a)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// A colour as light, with its strongest part at 1.
fn tint(c: Color) -> [f32; 3] {
    let linear = [c.r, c.g, c.b].map(|v| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    let most = linear.into_iter().fold(0.0, f32::max);
    linear.map(|v| v / most)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(p: &Picture, x: u32, y: u32) -> [i32; 3] {
        let mut one = [0];
        p.row(x, y, &mut one);
        let [_, r, g, b] = one[0].to_be_bytes().map(i32::from);
        [r, g, b]
    }

    #[test]
    fn it_is_the_sky_of_the_wallpaper() {
        // Pixels of `Scene{W: 1920, H: 1080, Mood: Night, Ring: true}.Paint()` in the brand repository.
        let sky = night_sky(1920, 1080);
        for (x, y, want) in KNOWN {
            let got = pixel(&sky, x, y);
            let far = got.iter().zip(want).map(|(a, b)| (a - b).abs()).max().unwrap();
            assert!(far <= 2, "{x},{y}: {got:?} instead of {want:?}");
        }
    }

    const KNOWN: [(u32, u32, [i32; 3]); 17] = [
        (0, 0, [24, 26, 29]),
        (40, 1020, [32, 34, 38]),
        (960, 540, [28, 30, 34]),
        (1180, 700, [36, 38, 41]),
        (1180, 98, [155, 145, 133]),
        (1180, 100, [174, 146, 112]),
        (1180, 104, [36, 36, 37]),
        (812, 224, [168, 153, 136]),
        (818, 230, [34, 35, 36]),
        (800, 212, [49, 48, 48]),
        (579, 700, [132, 118, 102]),
        (581, 700, [61, 52, 43]),
        (1770, 640, [23, 24, 27]),
        (700, 900, [29, 31, 34]),
        (640, 965, [78, 74, 70]),
        (1604, 275, [102, 89, 76]),
        (1919, 1079, [29, 30, 34]),
    ];

    #[test]
    fn the_even_sky_is_that_of_the_boot_screen() {
        // Window.SetBackgroundTopColor and …BottomColor in the script of the Plymouth theme.
        let want = [[0.0994, 0.1056, 0.1180], [0.1217, 0.1288, 0.1429]];
        for (got, want) in night_edges().iter().flatten().zip(want.iter().flatten()) {
            assert!((got / 255.0 - want).abs() < 0.002, "{:?}", night_edges().map(|e| e.map(|v| v / 255.0)));
        }
    }

    #[test]
    fn every_run_of_a_row_gives_the_same_pixels() {
        let sky = night_sky(1366, 768);
        let (mut whole, mut parts) = (vec![0; 1366], vec![0; 1366]);
        for y in [0, 75, 300, 767] {
            sky.row(0, y, &mut whole);
            for (i, part) in parts.chunks_mut(97).enumerate() {
                sky.row(i as u32 * 97, y, part);
            }
            assert_eq!(whole, parts);
        }
    }

    #[test]
    fn upright_screens_see_the_whole_width_of_the_ring() {
        let (x, _, r) = moon(1080.0, 1920.0);
        assert!(x - r > 0.0 && x + r < 1100.0);
        pixel(&night_sky(1080, 1920), 1079, 1919);
        pixel(&night_sky(1, 1), 0, 0);
    }
}
