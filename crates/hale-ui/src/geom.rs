//! Rectangles: [`Rect`] in logical units for layout, [`Px`] in device pixels for drawing.

/// A rectangle in logical units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub w: f32,
    /// Height.
    pub h: f32,
}

impl Rect {
    /// A rectangle from its corner and size.
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Whether the point lies inside.
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    /// Moves every edge inwards by `by`.
    pub fn inset(&self, by: f32) -> Self {
        Self::new(self.x + by, self.y + by, (self.w - 2.0 * by).max(0.0), (self.h - 2.0 * by).max(0.0))
    }

    /// The device pixels it covers; edges are rounded one by one so neighbours never overlap or gap.
    pub fn px(&self, scale: f32) -> Px {
        let r = |v: f32| (v * scale).round() as i32;
        Px::new(r(self.x), r(self.y), r(self.x + self.w), r(self.y + self.h))
    }
}

/// A rectangle of device pixels; the right and bottom edges are outside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Px {
    /// Left edge.
    pub x0: i32,
    /// Top edge.
    pub y0: i32,
    /// First column that is outside.
    pub x1: i32,
    /// First row that is outside.
    pub y1: i32,
}

impl Px {
    /// A rectangle from its edges.
    pub const fn new(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        Self { x0, y0, x1, y1 }
    }

    /// Width, never negative.
    pub fn w(&self) -> i32 {
        (self.x1 - self.x0).max(0)
    }

    /// Height, never negative.
    pub fn h(&self) -> i32 {
        (self.y1 - self.y0).max(0)
    }

    /// Whether it covers no pixel.
    pub fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }

    /// Number of pixels.
    pub fn area(&self) -> i64 {
        i64::from(self.w()) * i64::from(self.h())
    }

    /// The part both cover.
    pub fn intersect(&self, o: &Px) -> Px {
        Px::new(self.x0.max(o.x0), self.y0.max(o.y0), self.x1.min(o.x1), self.y1.min(o.y1))
    }

    /// Whether the two share a pixel.
    pub fn touches(&self, o: &Px) -> bool {
        !self.intersect(o).is_empty()
    }

    /// The smallest rectangle around both.
    pub fn union(&self, o: &Px) -> Px {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        Px::new(self.x0.min(o.x0), self.y0.min(o.y0), self.x1.max(o.x1), self.y1.max(o.y1))
    }

    /// Moves every edge outwards by `by`.
    pub fn grow(&self, by: i32) -> Px {
        Px::new(self.x0 - by, self.y0 - by, self.x1 + by, self.y1 + by)
    }
}

/// Parts of the screen that have to be drawn again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Damage(Vec<Px>);

impl Damage {
    const MOST: usize = 48;

    /// Adds a rectangle, joining it with others where that costs little.
    pub fn add(&mut self, mut r: Px) {
        if r.is_empty() {
            return;
        }
        let mut i = 0;
        while i < self.0.len() {
            let both = self.0[i].union(&r);
            let waste = both.area() - self.0[i].area() - r.area();
            if waste <= 1024 || self.0[i].touches(&r) && waste <= both.area() / 4 {
                r = both;
                self.0.swap_remove(i);
                i = 0;
            } else {
                i += 1;
            }
        }
        self.0.push(r);
        if self.0.len() > Self::MOST {
            let all = self.0.iter().fold(Px::default(), |a, b| a.union(b));
            self.0.clear();
            self.0.push(all);
        }
    }

    /// Adds everything `other` holds.
    pub fn extend(&mut self, other: &Damage) {
        for r in &other.0 {
            self.add(*r);
        }
    }

    /// Forgets everything.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Whether nothing has to be drawn.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The rectangles.
    pub fn rects(&self) -> &[Px] {
        &self.0
    }

    /// Number of pixels in all rectangles.
    pub fn area(&self) -> i64 {
        self.0.iter().map(Px::area).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounding_leaves_no_gap_between_neighbours() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let (a, b) = (Rect::new(0.0, 0.0, 33.3, 10.0), Rect::new(33.3, 0.0, 20.0, 10.0));
            assert_eq!(a.px(scale).x1, b.px(scale).x0);
        }
    }

    #[test]
    fn damage_joins_neighbours_and_stays_short() {
        let mut d = Damage::default();
        d.add(Px::new(0, 0, 10, 10));
        d.add(Px::new(10, 0, 20, 10));
        assert_eq!(d.rects(), [Px::new(0, 0, 20, 10)]);
        for i in 0..200 {
            d.add(Px::new(i * 100, i * 90, i * 100 + 4, i * 90 + 4));
        }
        assert!(d.rects().len() <= Damage::MOST);
        assert!(d.rects().iter().any(|r| !r.intersect(&Px::new(19_900, 17_910, 19_904, 17_914)).is_empty()));
    }
}
