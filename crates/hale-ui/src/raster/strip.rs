//! A few rows of pixels and the shapes that can be drawn into them.

use crate::{
    geom::Px,
    text::{Mask, Pixels},
    tokens::Color,
};

/// `x * a / 255`, rounded, on all four channels.
#[inline(always)]
pub(crate) fn scale(x: u32, a: u32) -> u32 {
    let part = |v: u32| {
        let t = v * a + 0x80_0080;
        ((t + ((t >> 8) & 0xFF_00FF)) >> 8) & 0xFF_00FF
    };
    part(x & 0xFF_00FF) | part((x >> 8) & 0xFF_00FF) << 8
}

/// Premultiplied ARGB of a colour.
#[inline]
pub(crate) fn premultiplied(c: Color) -> u32 {
    let solid = 0xFF00_0000 | u32::from(c.r) << 16 | u32::from(c.g) << 8 | u32::from(c.b);
    if c.a == 255 { solid } else { scale(solid, u32::from(c.a)) }
}

/// Lays the premultiplied `src` over `dst`.
#[inline(always)]
pub(crate) fn over(dst: u32, src: u32) -> u32 {
    src + scale(dst, 255 - (src >> 24))
}

/// Which corners of a box are rounded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Corners {
    pub top: bool,
    pub bottom: bool,
}

impl Corners {
    pub const ALL: Self = Self { top: true, bottom: true };
    pub const TOP: Self = Self { top: true, bottom: false };
}

/// Rows of a picture: `area` says which pixels of the screen `pixels` holds.
pub(crate) struct Strip<'a> {
    pub pixels: &'a mut [u32],
    pub area: Px,
}

impl Strip<'_> {
    /// The pixels of row `y` from `x0` to `x1`; both have to lie inside the strip.
    #[inline]
    pub fn row(&mut self, y: i32, x0: i32, x1: i32) -> &mut [u32] {
        let start = ((y - self.area.y0) * self.area.w()) as usize;
        &mut self.pixels[start + (x0 - self.area.x0) as usize..start + (x1 - self.area.x0) as usize]
    }

    fn cover(&mut self, x: i32, y: i32, src: u32, amount: f32) {
        if amount > 0.0 && x >= self.area.x0 && x < self.area.x1 {
            let p = &mut self.row(y, x, x + 1)[0];
            *p = over(*p, scale(src, (amount.min(1.0) * 255.0 + 0.5) as u32));
        }
    }

    /// A box with a solid colour.
    pub fn fill(&mut self, clip: Px, area: Px, color: Color) {
        let a = area.intersect(&clip).intersect(&self.area);
        if a.is_empty() || color.a == 0 {
            return;
        }
        let src = premultiplied(color);
        for y in a.y0..a.y1 {
            let row = self.row(y, a.x0, a.x1);
            if color.a == 255 {
                row.fill(src);
            } else {
                row.iter_mut().for_each(|p| *p = over(*p, src));
            }
        }
    }

    /// A box with rounded corners.
    pub fn rounded(&mut self, clip: Px, area: Px, radius: f32, corners: Corners, color: Color) {
        let r = radius.min(area.w() as f32 / 2.0).min(area.h() as f32 / 2.0);
        let deep = r.ceil() as i32;
        let (top, bottom) = (if corners.top { deep } else { 0 }, if corners.bottom { deep } else { 0 });
        self.fill(clip, Px::new(area.x0, area.y0 + top, area.x1, area.y1 - bottom), color);
        let src = premultiplied(color);
        let visible = area.intersect(&clip).intersect(&self.area);
        for y in (visible.y0..visible.y1).filter(|y| *y < area.y0 + top || *y >= area.y1 - bottom) {
            self.fill(clip, Px::new(area.x0 + deep, y, area.x1 - deep, y + 1), color);
            for x in (area.x0..area.x0 + deep).chain(area.x1 - deep..area.x1) {
                if x >= visible.x0 && x < visible.x1 {
                    self.cover(x, y, src, corner(x, y, area, (r, r), (r, r)));
                }
            }
        }
    }

    /// The edge of a box: `edge` is the width of the left, top, right and bottom side.
    pub fn frame(&mut self, clip: Px, area: Px, radius: f32, corners: Corners, edge: [i32; 4], color: Color) {
        let visible = area.intersect(&clip).intersect(&self.area);
        if visible.is_empty() || color.a == 0 {
            return;
        }
        let src = premultiplied(color);
        let [left, top, right, bottom] = edge;
        let inner = Px::new(area.x0 + left, area.y0 + top, area.x1 - right, area.y1 - bottom);
        let up = if corners.top { radius } else { 0.0 };
        let down = if corners.bottom { radius } else { 0.0 };
        let side = left.max(right) as f32;
        let hole =
            |r: f32, edge: i32| if r <= side || r <= edge as f32 { (0.0, 0.0) } else { (r - side, r - edge as f32) };
        let (hole_up, hole_down) = (hole(up, top), hole(down, bottom));
        let deep = (radius.ceil() as i32).max(left).max(right) + 1;
        for y in visible.y0..visible.y1 {
            let straight = y >= area.y0 + deep.max(top) && y < area.y1 - deep.max(bottom);
            if straight {
                self.fill(clip, Px::new(area.x0, y, area.x0 + left, y + 1), color);
                self.fill(clip, Px::new(area.x1 - right, y, area.x1, y + 1), color);
                continue;
            }
            for x in visible.x0..visible.x1 {
                if x >= area.x0 + deep && x < area.x1 - deep {
                    // Between the corners the whole run is drawn once, at its first pixel.
                    if (y < inner.y0 || y >= inner.y1) && x == visible.x0.max(area.x0 + deep) {
                        self.fill(clip, Px::new(x, y, visible.x1.min(area.x1 - deep), y + 1), color);
                    }
                    continue;
                }
                let out = corner(x, y, area, (up, up), (down, down));
                let into = if x >= inner.x0 && x < inner.x1 && y >= inner.y0 && y < inner.y1 {
                    corner(x, y, inner, hole_up, hole_down)
                } else {
                    0.0
                };
                self.cover(x, y, src, out - into);
            }
        }
    }

    /// A line whose colour changes from left to right.
    pub fn gradient(&mut self, clip: Px, area: Px, stops: &[(f32, Color)]) {
        let a = area.intersect(&clip).intersect(&self.area);
        if a.is_empty() || stops.is_empty() {
            return;
        }
        let width = area.w().max(1) as f32;
        for x in a.x0..a.x1 {
            let at = ((x - area.x0) as f32 + 0.5) / width;
            let next = stops.iter().position(|s| s.0 >= at).unwrap_or(stops.len());
            let color = if next == 0 {
                stops[0].1
            } else if next == stops.len() {
                stops[next - 1].1
            } else {
                let (p, q) = (stops[next - 1], stops[next]);
                p.1.mix(q.1, (at - p.0) / (q.0 - p.0).max(1e-6))
            };
            let src = premultiplied(color);
            for y in a.y0..a.y1 {
                let p = &mut self.row(y, x, x + 1)[0];
                *p = over(*p, src);
            }
        }
    }

    /// The soft shadow of a box; `blur` is the distance over which it fades.
    pub fn shadow(&mut self, clip: Px, area: Px, blur: f32, color: Color) {
        let a = area.grow(blur.ceil() as i32).intersect(&clip).intersect(&self.area);
        if a.is_empty() || color.a == 0 {
            return;
        }
        let sigma = blur / 2.0;
        let side = |v: f32, lo: i32, hi: i32| (step((v - lo as f32) / sigma) - step((v - hi as f32) / sigma)).max(0.0);
        let across: Vec<f32> = (a.x0..a.x1).map(|x| side(x as f32 + 0.5, area.x0, area.x1)).collect();
        let src = premultiplied(color);
        for y in a.y0..a.y1 {
            let down = side(y as f32 + 0.5, area.y0, area.y1);
            for (p, x) in self.row(y, a.x0, a.x1).iter_mut().zip(&across) {
                *p = over(*p, scale(src, (x * down * 255.0 + 0.5) as u32));
            }
        }
    }

    /// A mask in one colour, or a coloured one as it is. `(x, y)` is its reference point.
    pub fn mask(&mut self, clip: Px, x: i32, y: i32, mask: &Mask, color: Color) {
        let (left, top) = (x + mask.left, y - mask.top);
        let a = Px::new(left, top, left + mask.w, top + mask.h).intersect(&clip).intersect(&self.area);
        if a.is_empty() {
            return;
        }
        let src = premultiplied(color);
        for y in a.y0..a.y1 {
            let from = ((y - top) * mask.w + a.x0 - left) as usize;
            let row = self.row(y, a.x0, a.x1);
            match &mask.pixels {
                Pixels::Cover(data) => {
                    for (p, c) in row.iter_mut().zip(&data[from..]) {
                        match c {
                            0 => {}
                            255 => *p = over(*p, src),
                            c => *p = over(*p, scale(src, u32::from(*c))),
                        }
                    }
                }
                Pixels::Color(data) => {
                    for (p, c) in row.iter_mut().zip(data[from * 4..].as_chunks::<4>().0) {
                        let c = premultiplied(Color::rgba(c[0], c[1], c[2], c[3]));
                        *p = over(*p, scale(c, u32::from(color.a)));
                    }
                }
            }
        }
    }

    /// Lays a finished layer of the same size over this strip.
    pub fn layer(&mut self, clip: Px, layer: &[u32], area: Px, radius: f32, corners: Corners, opacity: u8) {
        let a = area.intersect(&clip).intersect(&self.area);
        if a.is_empty() {
            return;
        }
        let (up, down) = (if corners.top { radius } else { 0.0 }, if corners.bottom { radius } else { 0.0 });
        let deep = radius.ceil() as i32;
        for y in a.y0..a.y1 {
            let from = ((y - self.area.y0) * self.area.w() + a.x0 - self.area.x0) as usize;
            let edge = y < area.y0 + deep || y >= area.y1 - deep;
            for (i, (p, s)) in self.row(y, a.x0, a.x1).iter_mut().zip(&layer[from..]).enumerate() {
                // Most of a layer is empty.
                if *s == 0 {
                    continue;
                }
                let x = a.x0 + i as i32;
                let mut amount = u32::from(opacity);
                if edge && (x < area.x0 + deep || x >= area.x1 - deep) {
                    amount = (amount as f32 * corner(x, y, area, (up, up), (down, down)) + 0.5) as u32;
                }
                *p = over(*p, scale(*s, amount));
            }
        }
    }
}

/// A smooth step that comes close to the integral of a bell curve.
fn step(v: f32) -> f32 {
    let t = (v / 4.0 + 0.5).clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// How much of a pixel lies inside a box whose upper and lower corners are quarter ellipses.
fn corner(x: i32, y: i32, area: Px, up: (f32, f32), down: (f32, f32)) -> f32 {
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    let (left, right) = (px - area.x0 as f32, area.x1 as f32 - px);
    let (above, below) = (py - area.y0 as f32, area.y1 as f32 - py);
    let ((rx, ry), dy) = if above < below { (up, above) } else { (down, below) };
    let dx = left.min(right);
    if rx <= 0.0 || ry <= 0.0 || dx >= rx || dy >= ry {
        return 1.0;
    }
    let (u, v) = ((rx - dx) / rx, (ry - dy) / ry);
    let far = (u * u + v * v).sqrt();
    if far <= 1e-6 {
        return 1.0;
    }
    let slope = ((u / rx).powi(2) + (v / ry).powi(2)).sqrt() / far;
    (0.5 - (far - 1.0) / slope).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Color = Color::rgba(255, 255, 255, 255);
    const ALL: Px = Px::new(0, 0, 40, 40);

    fn draw(f: impl FnOnce(&mut Strip)) -> Vec<u32> {
        let mut pixels = vec![0xFF00_0000; 1600];
        f(&mut Strip { pixels: &mut pixels, area: ALL });
        pixels
    }

    fn sum(p: &[u32]) -> f32 {
        p.iter().map(|v| (v & 255) as f32 / 255.0).sum()
    }

    #[test]
    fn blending_is_exact_at_both_ends() {
        assert_eq!(over(0xFF12_3456, 0), 0xFF12_3456);
        assert_eq!(over(0xFF12_3456, 0xFFAB_CDEF), 0xFFAB_CDEF);
        assert_eq!(scale(0xFFFF_FFFF, 128), 0x8080_8080);
        for a in 0..=255 {
            assert_eq!(over(0xFF00_0000, scale(0xFFFF_FFFF, a)) >> 24, 255, "a solid ground stays solid");
        }
    }

    #[test]
    fn a_rounded_box_loses_only_its_corners() {
        let area = Px::new(5, 5, 35, 25);
        let p = draw(|s| s.rounded(ALL, area, 5.0, Corners::ALL, WHITE));
        let lost = 600.0 - sum(&p);
        let expected = 4.0 * (25.0 - std::f32::consts::PI * 25.0 / 4.0);
        assert!((lost - expected).abs() < 0.8, "{lost} instead of {expected}");
        assert_eq!(p[5 * 40 + 20], 0xFFFF_FFFF);
    }

    #[test]
    fn a_frame_is_a_box_without_its_middle() {
        let area = Px::new(4, 4, 36, 30);
        let p = draw(|s| s.frame(ALL, area, 5.0, Corners::ALL, [1, 1, 1, 3], WHITE));
        assert_eq!(p[4 * 40 + 20], 0xFFFF_FFFF, "upper edge");
        assert_eq!(p[5 * 40 + 20], 0xFF00_0000, "middle");
        assert_eq!(p[27 * 40 + 20], 0xFFFF_FFFF, "lower edge is three deep");
        assert_eq!(p[26 * 40 + 20], 0xFF00_0000);
        assert_eq!(p[15 * 40 + 4], 0xFFFF_FFFF, "left edge");
        assert_eq!(p[15 * 40 + 35], 0xFFFF_FFFF, "right edge");
        assert_eq!(p[4 * 40 + 4], 0xFF00_0000, "corner");
    }

    #[test]
    fn strips_give_the_same_pixels_as_one_piece() {
        let paint = |s: &mut Strip| {
            s.rounded(ALL, Px::new(3, 3, 37, 31), 7.0, Corners::ALL, WHITE);
            s.shadow(ALL, Px::new(10, 10, 20, 20), 9.0, Color::rgba(0, 0, 0, 120));
            s.frame(ALL, Px::new(6, 6, 30, 30), 5.0, Corners::TOP, [2, 1, 2, 4], Color::rgba(200, 40, 9, 90));
        };
        let whole = draw(paint);
        let mut parts = vec![0xFF00_0000; 1600];
        for y in (0..40).step_by(7) {
            let area = Px::new(0, y, 40, (y + 7).min(40));
            let range = (y * 40) as usize..(area.y1 * 40) as usize;
            paint(&mut Strip { pixels: &mut parts[range], area });
        }
        assert_eq!(whole, parts);
    }
}
