//! The pointer: where it is, and its picture drawn into ours. The hardware's own pointer is not used, so
//! that it looks and behaves the same on every device.

use super::output::Output;
use crate::{
    geom::{Damage, Px},
    input::Event,
    tokens::{Color, Palette},
};
use swash::zeno::{Fill, Join, Mask, Stroke, Transform};

/// An arrow on a grid of 24, its tip at (4, 2.5).
const ARROW: &str = "M4 2.500 4 19.200 8.300 15.300 11 21.400 13.700 20.200 11 14.200 16.800 13.800z";
const TIP: (f32, f32) = (4.0, 2.5);

/// The arrow at a place on a monitor.
pub(super) struct Sprite {
    pixels: Vec<u32>,
    side: i32,
    x: i32,
    y: i32,
}

impl Sprite {
    fn new(scale: f32, palette: &Palette) -> Self {
        let side = (24.0 * scale).ceil() as u32;
        let to = Some(Transform::scale(scale, scale));
        let mut edge = vec![0u8; (side * side) as usize];
        let mut body = edge.clone();
        let mut line = Stroke::new(2.4);
        line.join(Join::Round);
        Mask::new(ARROW).style(line).transform(to).size(side, side).render_into(&mut edge, None);
        Mask::new(ARROW).style(Fill::NonZero).transform(to).size(side, side).render_into(&mut body, None);
        let mix = |(edge, body): (u8, u8)| {
            // The body lies on its edge; both are opaque colours, premultiplied by their cover.
            let part = |c: Color, by: u32| [c.r, c.g, c.b].map(|v| u32::from(v) * by / 255);
            let (over, under) = (u32::from(body), u32::from(edge) * (255 - u32::from(body)) / 255);
            let (a, b) = (part(palette.text, over), part(palette.base, under));
            (over + under) << 24 | (a[0] + b[0]) << 16 | (a[1] + b[1]) << 8 | (a[2] + b[2])
        };
        Self { pixels: edge.into_iter().zip(body).map(mix).collect(), side: side as i32, x: 0, y: 0 }
    }

    fn area(&self) -> Px {
        Px::new(self.x, self.y, self.x + self.side, self.y + self.side)
    }

    /// Blends one row over finished pixels that start at column `x` of row `y`.
    pub fn over(&self, y: i32, x: i32, to: &mut [u8]) {
        if y < self.y || y >= self.y + self.side {
            return;
        }
        let (from, end) = (x.max(self.x), (x + (to.len() / 4) as i32).min(self.x + self.side));
        for column in from..end {
            let source = self.pixels[((y - self.y) * self.side + column - self.x) as usize];
            let rest = 255 - (source >> 24);
            if rest == 255 {
                continue;
            }
            let at = ((column - x) * 4) as usize;
            for (i, byte) in to[at..at + 3].iter_mut().enumerate() {
                *byte = ((source >> (8 * i) & 255) + (u32::from(*byte) * rest + 127) / 255) as u8;
            }
        }
    }
}

/// What a mouse, touchpad or touchscreen did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Motion {
    /// Moved by so many logical units.
    By(f32, f32),
    /// Is at this part of the screen, both from 0 to 1.
    To(f32, f32),
    /// The main button.
    Button(bool),
    /// The wheel or two fingers, in logical units.
    Scroll(f32),
    /// A finger touched the screen, moved on it, or left it.
    Touch(Option<(f32, f32)>),
}

/// Where the pointer is.
pub(super) struct Pointer {
    /// The program wants one.
    pub wanted: bool,
    seen: bool,
    screen: usize,
    at: (f32, f32),
    sprite: Option<Sprite>,
}

impl Pointer {
    pub fn new(wanted: bool) -> Self {
        Self { wanted, seen: false, screen: 0, at: (0.0, 0.0), sprite: None }
    }

    /// The picture for a monitor, if the pointer is on it.
    pub fn sprite(&self, screen: usize) -> Option<&Sprite> {
        self.sprite.as_ref().filter(|_| self.seen && self.screen == screen)
    }

    /// Forgets the picture, because monitors or colours changed.
    pub fn renew(&mut self, outputs: &[Output]) {
        self.sprite = None;
        self.screen = self.screen.min(outputs.len().saturating_sub(1));
    }

    fn damage(&self, outputs: &mut [Output]) {
        if let (Some(s), Some(o)) = (self.sprite(self.screen), outputs.get_mut(self.screen)) {
            let mut d = Damage::default();
            d.add(s.area().intersect(&o.size));
            o.stale(&d);
        }
    }

    /// Hides it, while someone types or when it is not wanted.
    pub fn hide(&mut self, outputs: &mut [Output]) {
        self.damage(outputs);
        self.seen = false;
    }

    /// Moves it and says what the program has to know.
    pub fn moved(&mut self, motion: Motion, outputs: &mut [Output], palette: &Palette, out: &mut Vec<Event>) {
        if outputs.is_empty() || !self.wanted {
            return;
        }
        let size = |o: &Output| (o.size.w() as f32 / o.scale, o.size.h() as f32 / o.scale);
        match motion {
            Motion::Button(down) => return out.push(Event::Button(down)),
            Motion::Scroll(by) => return out.push(Event::Scroll(by)),
            Motion::Touch(None) => {
                out.push(Event::Button(false));
                return out.push(Event::Leave);
            }
            Motion::Touch(Some((x, y))) => {
                self.hide(outputs);
                let (w, h) = size(&outputs[0]);
                return out.push(Event::Move { screen: 0, x: x * w, y: y * h });
            }
            Motion::By(..) | Motion::To(..) => {}
        }
        self.damage(outputs);
        if self.sprite.is_none() {
            let (w, h) = size(&outputs[self.screen]);
            self.at = (w / 2.0, h / 2.0);
        }
        let before = self.screen;
        self.place(motion, &outputs.iter().map(size).collect::<Vec<_>>());
        let o = &outputs[self.screen];
        if self.sprite.is_none() || before != self.screen {
            self.sprite = Some(Sprite::new(o.scale, palette));
        }
        if let Some(s) = &mut self.sprite {
            s.x = ((self.at.0 - TIP.0) * o.scale).round() as i32;
            s.y = ((self.at.1 - TIP.1) * o.scale).round() as i32;
        }
        self.seen = true;
        self.damage(outputs);
        out.push(Event::Move { screen: self.screen, x: self.at.0, y: self.at.1 });
    }

    /// The monitors stand next to each other, in their order.
    fn place(&mut self, motion: Motion, sizes: &[(f32, f32)]) {
        let (mut x, mut y) = match motion {
            Motion::By(dx, dy) => (self.at.0 + dx, self.at.1 + dy),
            Motion::To(px, py) => (px * sizes[self.screen].0, py * sizes[self.screen].1),
            _ => self.at,
        };
        if x < 0.0 && self.screen > 0 {
            self.screen -= 1;
            x += sizes[self.screen].0;
        } else if x >= sizes[self.screen].0 && self.screen + 1 < sizes.len() {
            x -= sizes[self.screen].0;
            self.screen += 1;
        }
        let (w, h) = sizes[self.screen];
        x = x.clamp(0.0, w - 1.0);
        y = y.clamp(0.0, h - 1.0);
        self.at = (x, y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::Mood;

    #[test]
    fn the_arrow_has_a_body_and_an_edge() {
        for scale in [1.0, 1.25, 2.0] {
            let s = Sprite::new(scale, Mood::Night.palette());
            let solid = s.pixels.iter().filter(|p| **p >> 24 == 255).count() as f32;
            assert!((90.0..260.0).contains(&(solid / scale / scale)), "{solid} at {scale}");
            let mut row = vec![0u8; s.side as usize * 4];
            s.over((TIP.1 + 6.0) as i32, 0, &mut row);
            assert!(row.iter().any(|b| *b > 200) && row[row.len() - 1] == 0);
        }
    }

    #[test]
    fn it_walks_from_one_monitor_to_the_next() {
        let sizes = [(1366.0, 768.0), (1920.0, 1080.0)];
        let mut p = Pointer::new(true);
        p.at = (1360.0, 700.0);
        p.place(Motion::By(10.0, 0.0), &sizes);
        assert_eq!((p.screen, p.at), (1, (4.0, 700.0)));
        p.place(Motion::By(0.0, 9000.0), &sizes);
        assert_eq!(p.at, (4.0, 1079.0));
        p.place(Motion::By(-10.0, 0.0), &sizes);
        assert_eq!((p.screen, p.at), (0, (1360.0, 767.0)));
        p.place(Motion::By(-9000.0, 0.0), &sizes);
        assert_eq!(p.at.0, 0.0);
        p.place(Motion::To(0.5, 0.5), &sizes);
        assert_eq!(p.at, (683.0, 384.0));
    }
}
