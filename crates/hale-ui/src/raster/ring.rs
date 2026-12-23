//! The ring. Its forms carry the state, so their geometry is exact: every pixel's distance to the
//! ideal curve is computed, nothing is approximated by polygons and only pixels near the line are
//! visited. The numbers come from the brand's `ring` tokens.

use super::strip::{Strip, over, premultiplied, scale};
use crate::{
    geom::Px,
    tokens::{
        Color, RING_BROKEN_ANGLE, RING_BROKEN_APART, RING_BROKEN_SLIP, RING_OPEN_AT, RING_OPEN_GAP, RING_WORKING_ARC,
        RING_WORKING_WEIGHT,
    },
};

/// What the ring says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum RingState {
    /// Thin and closed: ready, or done.
    #[default]
    Idle,
    /// A part grows heavier inwards and travels clockwise.
    Working,
    /// Open: one clean gap that waits for the person.
    Waiting,
    /// Cut through, the halves slipped past each other.
    Failed,
    /// The gap closing, 0 (open) to 1 (closed): a key is being held.
    Closing(f32),
    /// The heavy part covering the ring from the top, 0 to 1: an installation advancing.
    Progress(f32),
}

/// A ring ready to be drawn, in device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RingShape {
    pub cx: f32,
    pub cy: f32,
    /// Outer diameter.
    pub size: f32,
    pub stroke: f32,
    pub state: RingState,
    /// How far the heavy part has travelled, in degrees.
    pub turn: f32,
}

/// The part that is heavier than the rest.
struct Heavy {
    /// Angle of the centre of the round head, in degrees.
    head: f32,
    arc: f32,
    /// Weight at the tail and at the head.
    weight: (f32, f32),
    cap: (f32, f32),
}

fn point(r: f32, degrees: f32) -> (f32, f32) {
    let (s, c) = degrees.to_radians().sin_cos();
    (r * c, r * s)
}

impl RingShape {
    fn heavy(&self) -> Option<Heavy> {
        let radius = self.size / 2.0;
        let factor = if self.size < 26.0 { 3.0 } else { RING_WORKING_WEIGHT };
        let full = self.stroke * factor;
        let half = full / 2.0;
        let round = (half / (radius - half)).to_degrees();
        let (head, arc, tail) = match self.state {
            RingState::Working => (RING_OPEN_AT + self.turn - round, RING_WORKING_ARC, self.stroke * 0.9),
            RingState::Progress(p) => {
                let arc = 360.0 * p.clamp(0.0, 1.0);
                if arc <= 0.0 {
                    return None;
                }
                (-90.0 + arc, arc, full)
            }
            _ => return None,
        };
        Some(Heavy { head, arc, weight: (tail, full), cap: point(radius - half, head) })
    }

    /// The pixels the ring can touch.
    pub fn bounds(&self) -> Px {
        let slip = if self.state == RingState::Failed { self.size * 0.06 } else { 0.0 };
        let r = self.size / 2.0 + slip + 1.0;
        Px::new(
            (self.cx - r).floor() as i32,
            (self.cy - r).floor() as i32,
            (self.cx + r).ceil() as i32,
            (self.cy + r).ceil() as i32,
        )
    }

    /// Small rectangles that together hold the line but not the empty middle.
    pub fn tiles(&self) -> Vec<Px> {
        let all = self.bounds();
        let step = (all.w() / 20).max(16);
        let (slip, deep) = if self.state == RingState::Failed { (0.06, 0.21) } else { (0.0, 0.0) };
        let outer = self.size * (0.5 + slip) + 1.0;
        let inner = self.size * (0.5 - deep) - self.stroke * 3.0 - 1.0;
        let mut tiles = Vec::new();
        for y in (all.y0..all.y1).step_by(step as usize) {
            for x in (all.x0..all.x1).step_by(step as usize) {
                let t = Px::new(x, y, (x + step).min(all.x1), (y + step).min(all.y1));
                let near = |lo: i32, hi: i32, c: f32| (lo as f32 - c).max(c - hi as f32).max(0.0);
                let far = |lo: i32, hi: i32, c: f32| (lo as f32 - c).abs().max((hi as f32 - c).abs());
                let least = near(t.x0, t.x1, self.cx).hypot(near(t.y0, t.y1, self.cy));
                let most = far(t.x0, t.x1, self.cx).hypot(far(t.y0, t.y1, self.cy));
                if least <= outer && most >= inner {
                    tiles.push(t);
                }
            }
        }
        tiles
    }

    /// The pixels that differ from `before`, when all that changed is how far a gap is open or how far
    /// the progress is. `None` when more than that changed.
    pub fn change(&self, before: &Self) -> Option<Vec<Px>> {
        if (Self { state: self.state, ..*before }) != *self {
            return None;
        }
        let gap = |s: RingState| match s {
            RingState::Waiting => Some(RING_OPEN_GAP),
            RingState::Closing(p) => Some(RING_OPEN_GAP * (1.0 - p.clamp(0.0, 1.0))),
            RingState::Idle => Some(0.0),
            _ => None,
        };
        let outer = self.size / 2.0;
        let (weight, parts) = match (before.state, self.state) {
            (RingState::Progress(a), RingState::Progress(b)) => {
                let at = |p: f32| -90.0 + 360.0 * p.clamp(0.0, 1.0);
                let factor = if self.size < 26.0 { 3.0 } else { RING_WORKING_WEIGHT };
                (self.stroke * factor, vec![(at(a), at(b))])
            }
            (a, b) => {
                let (a, b) = (gap(a)? / 2.0, gap(b)? / 2.0);
                (self.stroke, vec![(RING_OPEN_AT + a, RING_OPEN_AT + b), (RING_OPEN_AT - a, RING_OPEN_AT - b)])
            }
        };
        let middle = outer - weight / 2.0;
        let step = weight.max(16.0);
        let reach = weight / 2.0 + step / 2.0 + 2.0;
        let mut out = Vec::new();
        for (from, to) in parts {
            let count = ((to - from).abs().to_radians() * middle / step).ceil() as i32;
            for i in 0..=count {
                let (x, y) = point(middle, from + (to - from) * i as f32 / count.max(1) as f32);
                let (x, y) = (self.cx + x, self.cy + y);
                let area = Px::new(
                    (x - reach).floor() as i32,
                    (y - reach).floor() as i32,
                    (x + reach).ceil() as i32,
                    (y + reach).ceil() as i32,
                );
                out.push(area.intersect(&self.bounds()));
            }
        }
        Some(out)
    }

    pub fn draw(&self, strip: &mut Strip, clip: Px, color: Color) {
        if self.state == RingState::Failed {
            let slip = point(RING_BROKEN_SLIP * self.size, RING_BROKEN_ANGLE);
            let apart = point(RING_BROKEN_APART * self.size, RING_BROKEN_ANGLE + 90.0);
            let radius = self.size / 2.0 - self.stroke / 2.0 - 0.075 * self.size;
            for side in [1.0, -1.0] {
                let (dx, dy) = ((slip.0 + apart.0) * side, (slip.1 + apart.1) * side);
                let normal = point(side, RING_BROKEN_ANGLE + 90.0);
                let half = self.stroke / 2.0;
                self.band(strip, clip, color, (dx, dy), radius + half, radius - half, |x, y, far| {
                    let line = half - (far - radius).abs();
                    line.min(x * normal.0 + y * normal.1) + 0.5
                });
            }
            return;
        }
        let outer = self.size / 2.0;
        let half = self.stroke / 2.0;
        let middle = outer - half;
        let gap = match self.state {
            RingState::Waiting => RING_OPEN_GAP,
            RingState::Closing(p) => RING_OPEN_GAP * (1.0 - p.clamp(0.0, 1.0)),
            _ => 0.0,
        };
        let (toward, wide) = (point(1.0, RING_OPEN_AT), (gap / 2.0).to_radians().cos());
        let ends = [point(middle, RING_OPEN_AT - gap / 2.0), point(middle, RING_OPEN_AT + gap / 2.0)];
        let thin = |x: f32, y: f32, far: f32| {
            if gap > 0.0 && x * toward.0 + y * toward.1 > wide * far {
                let d = ends.iter().map(|e| (x - e.0).hypot(y - e.1)).fold(f32::INFINITY, f32::min);
                return half - d + 0.5;
            }
            half - (far - middle).abs() + 0.5
        };
        match self.heavy() {
            None => self.band(strip, clip, color, (0.0, 0.0), outer, outer - self.stroke, thin),
            Some(h) => {
                let head = h.weight.1 / 2.0;
                self.band(strip, clip, color, (0.0, 0.0), outer, outer - h.weight.1, |x, y, far| {
                    let behind = (h.head - y.atan2(x).to_degrees()).rem_euclid(360.0);
                    let along = if behind <= h.arc {
                        let t = 1.0 - behind / h.arc;
                        let weight = h.weight.0 + (h.weight.1 - h.weight.0) * t.powf(1.15);
                        (outer - far).min(far - (outer - weight)) + 0.5
                    } else {
                        head - (x - h.cap.0).hypot(y - h.cap.1) + 0.5
                    };
                    along.max(thin(x, y, far))
                });
            }
        }
    }

    /// Visits the pixels between two circles around `(cx + shift)` and blends what `cover` returns.
    #[allow(clippy::too_many_arguments)]
    fn band(
        &self,
        strip: &mut Strip,
        clip: Px,
        color: Color,
        shift: (f32, f32),
        outer: f32,
        inner: f32,
        cover: impl Fn(f32, f32, f32) -> f32,
    ) {
        let (cx, cy) = (self.cx + shift.0, self.cy + shift.1);
        let area = self.bounds().intersect(&clip).intersect(&strip.area);
        let src = premultiplied(color);
        let (outer, inner) = (outer + 1.0, (inner - 1.0).max(0.0));
        for y in area.y0..area.y1 {
            let dy = y as f32 + 0.5 - cy;
            if dy.abs() >= outer {
                continue;
            }
            let wide = (outer * outer - dy * dy).sqrt();
            let hole = if dy.abs() < inner { (inner * inner - dy * dy).sqrt() } else { 0.0 };
            let left = ((cx - wide).floor() as i32, (cx - hole).ceil() as i32);
            let right = ((cx + hole).floor() as i32, (cx + wide).ceil() as i32);
            let spans = if left.1 >= right.0 { [(left.0, right.1), (0, 0)] } else { [left, right] };
            for (x0, x1) in spans {
                let (x0, x1) = (x0.max(area.x0), x1.min(area.x1));
                if x0 >= x1 {
                    continue;
                }
                for (i, p) in strip.row(y, x0, x1).iter_mut().enumerate() {
                    let dx = (x0 + i as i32) as f32 + 0.5 - cx;
                    let amount = cover(dx, dy, dx.hypot(dy));
                    if amount > 0.0 {
                        *p = over(*p, scale(src, (amount.min(1.0) * 255.0 + 0.5) as u32));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    fn draw(size: f32, stroke: f32, state: RingState) -> (Vec<u32>, i32) {
        let side = size as i32 + 40;
        let area = Px::new(0, 0, side, side);
        let mut pixels = vec![0xFF00_0000; (side * side) as usize];
        let c = side as f32 / 2.0;
        let ring = RingShape { cx: c, cy: c, size, stroke, state, turn: 0.0 };
        ring.draw(&mut Strip { pixels: &mut pixels, area }, area, Color::rgba(255, 255, 255, 255));
        (pixels, side)
    }

    fn ink(p: &[u32]) -> f32 {
        p.iter().map(|v| (v & 255) as f32 / 255.0).sum()
    }

    #[test]
    fn the_line_has_the_area_it_should_have() {
        for (size, stroke) in [(32.0, 2.0), (20.0, 1.6), (440.0, 5.0)] {
            let round = PI * (size - stroke) * stroke;
            let (p, _) = draw(size, stroke, RingState::Idle);
            assert!((ink(&p) / round - 1.0).abs() < 0.02, "idle {size}");
            let (p, _) = draw(size, stroke, RingState::Closing(1.0));
            assert!((ink(&p) / round - 1.0).abs() < 0.02, "closed {size}");
            let open = round * 300.0 / 360.0 + PI * stroke * stroke / 4.0;
            let (p, _) = draw(size, stroke, RingState::Waiting);
            assert!((ink(&p) / open - 1.0).abs() < 0.02, "waiting {size}");
            let broken = PI * 2.0 * (size / 2.0 - stroke / 2.0 - 0.075 * size) * stroke;
            let (p, _) = draw(size, stroke, RingState::Failed);
            assert!((ink(&p) / broken - 1.0).abs() < 0.02, "failed {size}");
        }
    }

    #[test]
    fn the_gap_faces_up_and_right() {
        let (p, side) = draw(200.0, 4.0, RingState::Waiting);
        let at = |deg: f32| {
            let (x, y) = point(98.0, deg);
            p[((side as f32 / 2.0 + y) as i32 * side + (side as f32 / 2.0 + x) as i32) as usize] & 255
        };
        assert_eq!(at(-40.0), 0);
        assert_eq!(at(-62.0), 0);
        assert_eq!(at(-76.0), 255);
        assert_eq!(at(-4.0), 255);
    }

    #[test]
    fn progress_covers_its_share() {
        let thin = PI * 196.0 * 4.0;
        let heavy = PI * (200.0 - 11.2) * 11.2;
        for part in [0.25_f32, 0.5, 1.0] {
            let (p, _) = draw(200.0, 4.0, RingState::Progress(part));
            let cap = if part < 1.0 { PI * 11.2 * 11.2 / 8.0 } else { 0.0 };
            let expected = heavy * part + thin * (1.0 - part) + cap;
            assert!((ink(&p) / expected - 1.0).abs() < 0.02, "{part}: {} instead of {expected}", ink(&p));
        }
    }

    #[test]
    fn a_change_holds_every_pixel_that_differs() {
        use RingState::{Closing, Idle, Progress, Waiting};
        let pairs = [
            (Waiting, Closing(0.0)),
            (Waiting, Closing(0.03)),
            (Closing(0.2), Closing(0.9)),
            (Closing(0.99), Idle),
            (Progress(0.0), Progress(0.01)),
            (Progress(0.42), Progress(0.47)),
            (Progress(0.95), Progress(1.0)),
        ];
        for (size, stroke) in [(32.0, 2.0), (440.0, 5.0), (300.0, 14.0)] {
            for (a, b) in pairs {
                let ((old, side), (new, _)) = (draw(size, stroke, a), draw(size, stroke, b));
                let c = side as f32 / 2.0;
                let ring = |state| RingShape { cx: c, cy: c, size, stroke, state, turn: 0.0 };
                let areas = ring(b).change(&ring(a)).expect("only the gap or the progress is different");
                for i in (0..old.len()).filter(|i| old[*i] != new[*i]) {
                    let (x, y) = (i as i32 % side, i as i32 / side);
                    let held = areas.iter().any(|t| t.touches(&Px::new(x, y, x + 1, y + 1)));
                    assert!(held, "{a:?} to {b:?} at {size}: {x},{y}");
                }
                assert!(ring(b).change(&RingShape { cx: c + 1.0, ..ring(a) }).is_none());
            }
        }
        let ring = |state| RingShape { cx: 500.0, cy: 500.0, size: 854.0, stroke: 14.0, state, turn: 0.0 };
        let small: i64 = ring(Closing(0.51)).change(&ring(Closing(0.5))).unwrap().iter().map(Px::area).sum();
        assert!(small < 8000, "one frame of closing redraws {small} pixels");
        assert!(ring(RingState::Failed).change(&ring(Idle)).is_none());
    }

    #[test]
    fn tiles_hold_the_whole_line() {
        for state in [RingState::Idle, RingState::Working, RingState::Waiting, RingState::Failed] {
            let (p, side) = draw(440.0, 5.0, state);
            let c = side as f32 / 2.0;
            let tiles = RingShape { cx: c, cy: c, size: 440.0, stroke: 5.0, state, turn: 0.0 }.tiles();
            let share = tiles.iter().map(Px::area).sum::<i64>() as f32 / (440.0 * 440.0);
            assert!(share < if state == RingState::Failed { 1.0 } else { 0.4 }, "{state:?} covers {share}");
            for (i, v) in p.iter().enumerate().filter(|(_, v)| *v & 255 != 0) {
                let (x, y) = (i as i32 % side, i as i32 / side);
                assert!(tiles.iter().any(|t| t.touches(&Px::new(x, y, x + 1, y + 1))), "{state:?} {x},{y} {v:x}");
            }
        }
    }
}
