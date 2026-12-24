//! Pictures: a wallpaper behind a screen, a photo of a person.

use crate::{geom::Px, raster::Strip, tokens::Color};
use std::sync::atomic::{AtomicU64, Ordering};

/// A picture that is drawn pixel by pixel; scale it to the size it is shown at first.
pub struct Picture {
    w: i32,
    h: i32,
    source: Source,
    id: u64,
}

/// Gives a run of pixels: from this column, in this row.
type Painter = dyn Fn(u32, u32, &mut [u32]);

enum Source {
    Pixels(Vec<u32>),
    Painter(Box<Painter>),
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture {}x{}", self.w, self.h)
    }
}

static NEXT: AtomicU64 = AtomicU64::new(1);

impl Picture {
    /// A picture from RGBA bytes. `None` when the length does not match the size.
    pub fn from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Self> {
        let (w, h) = (i32::try_from(width).ok()?, i32::try_from(height).ok()?);
        if w == 0 || h == 0 || rgba.len() != (width as usize).checked_mul(height as usize)?.checked_mul(4)? {
            return None;
        }
        let pixels = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| crate::raster::premultiplied(Color::rgba(c[0], c[1], c[2], c[3])))
            .collect();
        Some(Self::new(w, h, Source::Pixels(pixels)))
    }

    /// A picture that is calculated whenever a part of it is drawn: `paint` fills a run of pixels from
    /// column `x` in row `y`, each as solid `0xFFRRGGBB`.
    pub fn painted(width: u32, height: u32, paint: impl Fn(u32, u32, &mut [u32]) + 'static) -> Self {
        let size = |v: u32| v.clamp(1, 1 << 15) as i32;
        Self::new(size(width), size(height), Source::Painter(Box::new(paint)))
    }

    fn new(w: i32, h: i32, source: Source) -> Self {
        Self { w, h, source, id: NEXT.fetch_add(1, Ordering::Relaxed) }
    }

    /// Copies a run of pixels.
    pub(crate) fn row(&self, x: u32, y: u32, out: &mut [u32]) {
        match &self.source {
            Source::Painter(paint) => paint(x, y, out),
            Source::Pixels(pixels) => {
                let from = y as usize * self.w as usize + x as usize;
                out.copy_from_slice(&pixels[from..from + out.len()]);
            }
        }
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.w as u32
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.h as u32
    }

    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    /// The same picture, worked out once and kept: four bytes a pixel, for one that lies below things that
    /// move.
    pub fn kept(self) -> Self {
        let Source::Painter(paint) = &self.source else { return self };
        let mut pixels = vec![0; self.w as usize * self.h as usize];
        pixels.chunks_exact_mut(self.w as usize).zip(0..).for_each(|(row, y)| paint(0, y, row));
        Self::new(self.w, self.h, Source::Pixels(pixels))
    }

    /// The picture scaled so that it fills `width` by `height`; what sticks out is cut off evenly.
    pub fn cover(&self, width: u32, height: u32) -> Self {
        let mut own = Vec::new();
        let from = match &self.source {
            Source::Pixels(pixels) => pixels,
            Source::Painter(_) => {
                own.resize((self.w * self.h) as usize, 0);
                own.chunks_exact_mut(self.w as usize).enumerate().for_each(|(y, row)| self.row(0, y as u32, row));
                &own
            }
        };
        let (tw, th) = (width.max(1) as f32, height.max(1) as f32);
        let zoom = (tw / self.w as f32).max(th / self.h as f32);
        let (dx, dy) = ((self.w as f32 - tw / zoom) / 2.0, (self.h as f32 - th / zoom) / 2.0);
        let taps = (1.0 / zoom).ceil().clamp(1.0, 8.0) as i32;
        let mut pixels = Vec::with_capacity((width.max(1) * height.max(1)) as usize);
        for y in 0..height.max(1) {
            for x in 0..width.max(1) {
                let mut sum = [0.0f32; 4];
                for j in 0..taps {
                    for i in 0..taps {
                        let u = dx + (x as f32 + (i as f32 + 0.5) / taps as f32) / zoom - 0.5;
                        let v = dy + (y as f32 + (j as f32 + 0.5) / taps as f32) / zoom - 0.5;
                        self.sample(from, u, v).iter().zip(&mut sum).for_each(|(a, b)| *b += a);
                    }
                }
                let n = (taps * taps) as f32;
                pixels.push(
                    sum.iter().enumerate().fold(0, |p, (i, v)| p | ((v / n + 0.5) as u32).min(255) << (24 - 8 * i)),
                );
            }
        }
        Self::new(width.max(1) as i32, height.max(1) as i32, Source::Pixels(pixels))
    }

    /// The middle of the picture as a circle of `size` pixels, for a photo inside a ring.
    pub fn round(&self, size: u32) -> Self {
        let mut cut = self.cover(size, size);
        let Source::Pixels(pixels) = &mut cut.source else { return cut };
        let (side, r) = (size.max(1) as usize, size.max(1) as f32 / 2.0);
        for (i, p) in pixels.iter_mut().enumerate() {
            let (dx, dy) = ((i % side) as f32 + 0.5 - r, (i / side) as f32 + 0.5 - r);
            let inside = (r - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
            *p = crate::raster::scale(*p, (inside * 255.0 + 0.5) as u32);
        }
        cut
    }

    fn sample(&self, pixels: &[u32], u: f32, v: f32) -> [f32; 4] {
        let (x, y) = (u.floor(), v.floor());
        let (fx, fy) = (u - x, v - y);
        let at = |dx: i32, dy: i32| {
            let (x, y) = ((x as i32 + dx).clamp(0, self.w - 1), (y as i32 + dy).clamp(0, self.h - 1));
            pixels[(y * self.w + x) as usize].to_be_bytes().map(f32::from)
        };
        let (a, b, c, d) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
        std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
    }

    pub(crate) fn draw(&self, strip: &mut Strip, clip: Px, area: Px) {
        let a = area.intersect(&clip).intersect(&strip.area);
        let a = a.intersect(&Px::new(area.x0, area.y0, area.x0 + self.w, area.y0 + self.h));
        if a.is_empty() {
            return;
        }
        for y in a.y0..a.y1 {
            let row = strip.row(y, a.x0, a.x1);
            let pixels = match &self.source {
                Source::Painter(paint) => {
                    paint((a.x0 - area.x0) as u32, (y - area.y0) as u32, row);
                    continue;
                }
                Source::Pixels(pixels) => pixels,
            };
            let from = ((y - area.y0) * self.w + a.x0 - area.x0) as usize;
            for (p, s) in row.iter_mut().zip(&pixels[from..]) {
                *p = crate::raster::over(*p, *s);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_keeps_the_middle_and_rejects_nonsense() {
        assert!(Picture::from_rgba(2, 2, &[0; 15]).is_none());
        let rgba: Vec<u8> = (0..16).flat_map(|i| if i % 4 < 2 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
        let p = Picture::from_rgba(4, 4, &rgba).unwrap().cover(8, 4);
        assert_eq!((p.width(), p.height()), (8, 4));
        let mut row = [0; 8];
        p.row(0, 0, &mut row);
        assert_eq!((row[0], row[7]), (0xFFFF_0000, 0xFF00_00FF));
    }

    #[test]
    fn a_round_picture_has_no_corners() {
        let p = Picture::from_rgba(3, 2, &[255; 24]).unwrap().round(40);
        let mut row = [0; 40];
        p.row(0, 0, &mut row);
        assert_eq!((row[0], row[39]), (0, 0));
        p.row(0, 20, &mut row);
        assert_eq!((row[1], row[20]), (u32::MAX, u32::MAX));
    }

    #[test]
    fn a_kept_picture_is_the_painted_one() {
        let count = std::rc::Rc::new(std::cell::Cell::new(0));
        let seen = count.clone();
        let p = Picture::painted(30, 20, move |x, y, row| {
            seen.set(seen.get() + 1);
            row.iter_mut().zip(x..).for_each(|(p, x)| *p = 0xFF00_0000 | x << 8 | y);
        });
        let p = p.kept();
        let mut row = [0; 4];
        for y in 0..20 {
            p.row(26, y, &mut row);
            assert_eq!(row, [26, 27, 28, 29].map(|x| 0xFF00_0000 | x << 8 | y));
        }
        assert_eq!((p.width(), p.height(), count.get()), (30, 20, 20));
    }

    #[test]
    fn a_painted_picture_only_works_out_what_is_drawn() {
        let p = Picture::painted(100, 50, |x, y, row| {
            assert!(row.len() <= 15 && x + row.len() as u32 <= 100 && y < 50);
            row.iter_mut().zip(x..).for_each(|(p, x)| *p = 0xFF00_0000 | x << 8 | y);
        });
        let mut pixels = vec![0; 200];
        let mut strip = Strip { pixels: &mut pixels, area: Px::new(95, 10, 115, 20) };
        p.draw(&mut strip, Px::new(0, 0, 200, 200), Px::new(10, 5, 110, 55));
        assert_eq!((pixels[0], pixels[14], pixels[15]), (0xFF00_0000 | 85 << 8 | 5, 0xFF00_0000 | 99 << 8 | 5, 0));
    }
}
