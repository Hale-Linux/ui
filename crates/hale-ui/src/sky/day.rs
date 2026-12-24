//! The sky by day: a cool blue above, warm paper towards the horizon, thin level cloud, and warm light
//! outside a ring. The formulas are those of `sky/day.go` in the brand repository, without the sun.

use super::{Curve, Halo, PLACE, View, dithered, noise, soft};
use crate::{
    picture::Picture,
    tokens::{Color, SKY_BOTTOM, SKY_LIGHT, SKY_MIDDLE, SKY_TOP, SKY_WARM},
};
use std::cell::RefCell;

/// Units between two points of the grid of clouds.
const CELL: f64 = 4.0;

/// The day sky with the light around a ring. The line of the ring itself is left to the page.
pub fn day_sky_around(width: u32, height: u32, halo: Halo) -> Picture {
    let sky = Day::new(View::around(halo, height), width, height);
    Picture::painted(width, height, move |x, y, row| sky.row(x, y, row))
}

struct Day {
    view: View,
    columns: usize,
    step: f32,
    cloud: Vec<f32>,
    glow: Curve,
    warmth: Curve,
    line: RefCell<Vec<f32>>,
}

impl Day {
    fn new(view: View, width: u32, height: u32) -> Self {
        let step = (CELL * view.unit).max(1.0);
        let columns = (f64::from(width) / step).ceil() as usize + 2;
        let rows = (f64::from(height) / step).ceil() as usize + 2;
        let mut cloud = Vec::with_capacity(columns * rows);
        for j in 0..rows {
            for i in 0..columns {
                let (dx, dy) = ((i as f64 * step - view.cx) / view.unit, (j as f64 * step - view.cy) / view.unit);
                cloud.push(veil(PLACE.0 + dx, PLACE.1 + dy) as f32);
            }
        }
        let glow = |far: f64| 0.62 * (0.72 * (-far / 48.0).exp() + 0.28 * (-far / 230.0).exp());
        Self {
            view,
            columns,
            step: step as f32,
            cloud,
            glow: Curve::new(0.0, 2400.0, 4801, glow),
            warmth: Curve::new(0.0, 180.0, 721, |far| 0.34 * (-far / 18.0).exp()),
            line: RefCell::default(),
        }
    }

    fn row(&self, x: u32, y: u32, row: &mut [u32]) {
        let (first, top) = (x as usize, y as usize);
        let y = y as f32 + 0.5;
        let v = y / self.step;
        let (j, fv) = (v as usize, v.fract());
        let above = j * self.columns;
        let from = (first as f32 / self.step) as usize;
        let to = (((first + row.len()) as f32 / self.step) as usize + 2).min(self.columns);
        let mut line = self.line.borrow_mut();
        line.clear();
        line.extend((from..to).map(|i| {
            let (a, b) = (self.cloud[above + i], self.cloud[above + self.columns + i]);
            a + (b - a) * fv
        }));

        let h = y / self.view.h as f32;
        let (upper, lower) = (soft(0.0, 0.58, h), soft(0.58, 1.0, h));
        let rgb = |c: Color| [c.r, c.g, c.b].map(f32::from);
        let [high, middle, low, light, warm] = [SKY_TOP, SKY_MIDDLE, SKY_BOTTOM, SKY_LIGHT, SKY_WARM].map(rgb);
        let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let base: [f32; 3] = std::array::from_fn(|i| mix(mix(high[i], middle[i], upper), low[i], lower));
        let fade = (1.15 - (-0.55 + 1.65 * h).abs()).clamp(0.15, 1.0) * 1.75;

        let unit = self.view.unit as f32;
        let radius = PLACE.2 as f32;
        let dy = (y - self.view.cy as f32) / unit;
        for (i, p) in row.iter_mut().enumerate() {
            let at = (first + i) as f32 + 0.5;
            let u = at / self.step;
            let column = u as usize - from;
            let (a, b) = (line[column], line[column + 1]);
            let n = (a + (b - a) * u.fract()) * fade;
            let dx = (at - self.view.cx as f32) / unit;
            let d = (dx * dx + dy * dy).sqrt();
            let out = d - radius;
            let edge = (out * unit + 0.5).clamp(0.0, 1.0);
            let far = out.max(0.0);
            let (glow, warmth) = (edge * self.glow.at(far), edge * self.warmth.at(far));
            let inside = 3.9 * (1.0 - edge) * (0.55 + 0.45 * (d / radius) * (d / radius));
            let color = std::array::from_fn(|k| {
                let c = base[k] + n * [1.0, 0.98, 0.93][k];
                mix(mix(c, light[k], glow), warm[k], warmth) - inside * [1.05, 1.0, 0.86][k]
            });
            *p = dithered(color, first + i, top);
        }
    }
}

/// The thin, level cloud of the morning: about 0 on average, 1 is one standard deviation.
fn veil(x: f64, y: f64) -> f64 {
    let (mut sum, mut weight, mut square) = (0.0, 1.0, 0.0);
    let (mut w, mut h) = (640.0, 120.0);
    for o in 1..=5 {
        let o = f64::from(o);
        sum += weight * (noise(x / w + 31.7 * o, y / h + 11.3 * o) - 0.5);
        square += weight * weight;
        (weight, w, h) = (weight * 0.55, w / 2.0, h / 2.0);
    }
    // The variance of one layer.
    sum / (square * 0.0362f64).sqrt()
}
