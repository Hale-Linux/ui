//! Pictures: a wallpaper behind a screen, a photo of a person.

use crate::{geom::Px, raster::Strip, tokens::Color};
use std::sync::atomic::{AtomicU64, Ordering};

/// A picture that is drawn pixel by pixel; scale it to the size it is shown at first.
pub struct Picture {
    w: i32,
    h: i32,
    pixels: Vec<u32>,
    id: u64,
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
        Some(Self { w, h, pixels, id: NEXT.fetch_add(1, Ordering::Relaxed) })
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

    /// The picture scaled so that it fills `width` by `height`; what sticks out is cut off evenly.
    pub fn cover(&self, width: u32, height: u32) -> Self {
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
                        self.sample(u, v).iter().zip(&mut sum).for_each(|(a, b)| *b += a);
                    }
                }
                let n = (taps * taps) as f32;
                pixels.push(
                    sum.iter().enumerate().fold(0, |p, (i, v)| p | ((v / n + 0.5) as u32).min(255) << (24 - 8 * i)),
                );
            }
        }
        Self { w: width.max(1) as i32, h: height.max(1) as i32, pixels, id: NEXT.fetch_add(1, Ordering::Relaxed) }
    }

    fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let (x, y) = (u.floor(), v.floor());
        let (fx, fy) = (u - x, v - y);
        let at = |dx: i32, dy: i32| {
            let (x, y) = ((x as i32 + dx).clamp(0, self.w - 1), (y as i32 + dy).clamp(0, self.h - 1));
            self.pixels[(y * self.w + x) as usize].to_be_bytes().map(f32::from)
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
            let from = ((y - area.y0) * self.w + a.x0 - area.x0) as usize;
            for (p, s) in strip.row(y, a.x0, a.x1).iter_mut().zip(&self.pixels[from..]) {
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
        assert_eq!(p.pixels[0], 0xFFFF_0000);
        assert_eq!(p.pixels[7], 0xFF00_00FF);
    }
}
