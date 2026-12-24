//! What one frame shows: a flat list of shapes in device pixels. Two lists are compared to find the
//! parts of the screen that changed, and only those are drawn again, a few rows at a time.

use crate::{
    geom::{Damage, Px},
    picture::Picture,
    raster::{Corners, Icons, RingShape, Strip},
    text::{Faces, Fonts, Glyphs, Mask, Shaped, Shaper},
    tokens::{Color, Palette},
};
use std::{collections::HashMap, hash::Hash, hash::Hasher, rc::Rc};

#[derive(Clone, Debug)]
pub(crate) enum Shape {
    Fill {
        color: Color,
        radius: f32,
        corners: Corners,
    },
    Frame {
        color: Color,
        radius: f32,
        corners: Corners,
        edge: [i32; 4],
    },
    Gradient {
        stops: Vec<(f32, Color)>,
    },
    Shadow {
        blur: f32,
        color: Color,
    },
    Text {
        text: Rc<Shaped>,
        x: f32,
        y: i32,
        fade: f32,
    },
    Icon {
        mask: Rc<Mask>,
        color: Color,
    },
    Ring {
        ring: RingShape,
        color: Color,
    },
    Picture {
        picture: Rc<Picture>,
    },
    /// Everything up to the matching `Close` is drawn on its own, then laid down as one piece.
    Open {
        opacity: u8,
        radius: f32,
        corners: Corners,
    },
    Close,
}

/// A shape, the pixels it covers and the part of them that may be seen.
#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub area: Px,
    pub clip: Px,
    pub shape: Shape,
}

impl Item {
    fn hash(&self) -> u64 {
        let mut h = std::hash::DefaultHasher::new();
        self.area.hash(&mut h);
        self.clip.hash(&mut h);
        std::mem::discriminant(&self.shape).hash(&mut h);
        match &self.shape {
            Shape::Fill { color, radius, corners } => (color, radius.to_bits(), corners).hash(&mut h),
            Shape::Frame { color, radius, corners, edge } => (color, radius.to_bits(), corners, edge).hash(&mut h),
            Shape::Gradient { stops } => stops.iter().for_each(|s| (s.0.to_bits(), s.1).hash(&mut h)),
            Shape::Shadow { blur, color } => (blur.to_bits(), color).hash(&mut h),
            Shape::Text { text, x, y, fade } => (text.id, x.to_bits(), y, fade.to_bits()).hash(&mut h),
            Shape::Icon { mask, color } => (Rc::as_ptr(mask) as usize, color).hash(&mut h),
            Shape::Ring { ring, color } => {
                format!("{:?}", ring.state).hash(&mut h);
                [ring.cx, ring.cy, ring.size, ring.stroke, ring.turn].map(f32::to_bits).hash(&mut h);
                color.hash(&mut h);
            }
            Shape::Picture { picture } => picture.id().hash(&mut h),
            Shape::Open { opacity, radius, corners } => (opacity, radius.to_bits(), corners).hash(&mut h),
            Shape::Close => {}
        }
        h.finish()
    }

    /// For a ring that closes or advances: the hash of the same ring one frame ago, and what differs.
    fn ring_before(&self, before: &Scene, left: &HashMap<u64, i32>) -> Option<(u64, Vec<Px>)> {
        let Shape::Ring { ring, color } = &self.shape else { return None };
        before.items.iter().zip(&before.hashes).find_map(|(old, hash)| match &old.shape {
            Shape::Ring { ring: r, color: c } if c == color && old.clip == self.clip => {
                left.get(hash).filter(|n| **n > 0)?;
                Some((*hash, ring.change(r)?))
            }
            _ => None,
        })
    }

    /// The pixels that change when this item appears or goes away.
    fn touch(&self, damage: &mut Damage) {
        match &self.shape {
            Shape::Ring { ring, .. } => ring.tiles().iter().for_each(|t| damage.add(t.intersect(&self.clip))),
            _ => damage.add(self.area.intersect(&self.clip)),
        }
    }
}

/// The tools needed to turn a scene into pixels; shared by all screens.
pub(crate) struct Studio {
    pub fonts: Fonts,
    pub shaper: Shaper,
    pub glyphs: Glyphs,
    pub icons: Icons,
    /// Every text on the page, for tests and for reading aloud.
    pub words: Vec<String>,
    /// Those of them with a line that ends inside a word.
    pub broken: Vec<String>,
    layers: Vec<Vec<u32>>,
    rows: Vec<u32>,
}

impl Studio {
    pub fn new() -> Self {
        Self {
            fonts: Fonts::new(),
            shaper: Shaper::new(),
            glyphs: Glyphs::new(),
            icons: Icons::new(),
            words: Vec::new(),
            broken: Vec::new(),
            layers: Vec::new(),
            rows: Vec::new(),
        }
    }

    /// Uses other fonts from the next page on. Nothing that was set before fits any more.
    pub fn set_faces(&mut self, faces: &Faces) {
        self.fonts = Fonts::with(faces);
        self.shaper = Shaper::new();
        self.glyphs = Glyphs::new();
    }
}

/// One frame.
#[derive(Debug, Default)]
pub(crate) struct Scene {
    pub items: Vec<Item>,
    pub size: Px,
    hashes: Vec<u64>,
}

/// Pixels worked on at a time; fits the second level cache of any processor.
const PIECE: i32 = 1 << 16;

impl Scene {
    pub fn new(size: Px, items: Vec<Item>) -> Self {
        let hashes = items.iter().map(Item::hash).collect();
        Self { items, size, hashes }
    }

    /// What has to be drawn again to go from `before` to this scene.
    pub fn damage_since(&self, before: &Scene) -> Damage {
        let mut damage = Damage::default();
        if before.size != self.size {
            damage.add(self.size);
            return damage;
        }
        if before.hashes == self.hashes {
            return damage;
        }
        let mut count: HashMap<u64, i32> = HashMap::with_capacity(self.hashes.len());
        before.hashes.iter().for_each(|h| *count.entry(*h).or_default() += 1);
        let mut kept_new = Vec::with_capacity(self.items.len());
        for (item, hash) in self.items.iter().zip(&self.hashes) {
            match count.get_mut(hash) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    kept_new.push(*hash);
                }
                _ => match item.ring_before(before, &count) {
                    Some((old, areas)) => {
                        *count.entry(old).or_default() -= 1;
                        kept_new.push(old);
                        areas.iter().for_each(|a| damage.add(a.intersect(&item.clip)));
                    }
                    None => item.touch(&mut damage),
                },
            }
        }
        let mut kept_old = Vec::with_capacity(kept_new.len());
        for (item, hash) in before.items.iter().zip(&before.hashes).rev() {
            match count.get_mut(hash) {
                Some(n) if *n > 0 => {
                    *n -= 1;
                    item.touch(&mut damage);
                }
                _ => kept_old.push(*hash),
            }
        }
        // The same shapes in another order lie above each other differently.
        if kept_old.iter().rev().ne(kept_new.iter()) {
            damage.add(self.size);
        }
        damage
    }

    /// Draws `area` and hands out finished rows: `put(y, x0, pixels)`.
    pub fn paint(&self, studio: &mut Studio, palette: &Palette, area: Px, mut put: impl FnMut(i32, i32, &[u32])) {
        let area = area.intersect(&self.size);
        if area.is_empty() {
            return;
        }
        let rows = (PIECE / area.w()).clamp(1, 64);
        let mut y = area.y0;
        while y < area.y1 {
            let piece = Px::new(area.x0, y, area.x1, (y + rows).min(area.y1));
            let mut pixels = std::mem::take(&mut studio.rows);
            pixels.clear();
            pixels.resize(piece.area() as usize, 0);
            self.piece(studio, palette, piece, &mut pixels);
            for (i, row) in pixels.chunks_exact(piece.w() as usize).enumerate() {
                put(piece.y0 + i as i32, piece.x0, row);
            }
            studio.rows = pixels;
            y = piece.y1;
        }
    }

    fn piece(&self, studio: &mut Studio, palette: &Palette, area: Px, ground: &mut [u32]) {
        let mut open: Vec<(&Item, Vec<u32>)> = Vec::new();
        for item in &self.items {
            match &item.shape {
                Shape::Open { .. } => {
                    let mut layer = studio.layers.pop().unwrap_or_default();
                    layer.clear();
                    layer.resize(ground.len(), 0);
                    open.push((item, layer));
                    continue;
                }
                Shape::Close => {
                    let Some((from, layer)) = open.pop() else { continue };
                    let Shape::Open { opacity, radius, corners } = from.shape else { continue };
                    let below = open.last_mut().map_or(&mut *ground, |o| &mut o.1);
                    Strip { pixels: below, area }.layer(from.clip, &layer, from.area, radius, corners, opacity);
                    studio.layers.push(layer);
                    continue;
                }
                _ => {}
            }
            if !item.area.intersect(&item.clip).touches(&area) {
                continue;
            }
            let pixels = open.last_mut().map_or(&mut *ground, |o| &mut o.1);
            draw(item, &mut Strip { pixels, area }, studio, palette);
        }
    }
}

fn draw(item: &Item, strip: &mut Strip, studio: &mut Studio, palette: &Palette) {
    let (area, clip) = (item.area, item.clip);
    match &item.shape {
        Shape::Fill { color, radius, corners } => strip.rounded(clip, area, *radius, *corners, *color),
        Shape::Frame { color, radius, corners, edge } => strip.frame(clip, area, *radius, *corners, *edge, *color),
        Shape::Gradient { stops } => strip.gradient(clip, area, stops),
        Shape::Shadow { blur, color } => {
            let blur_px = blur.ceil() as i32;
            strip.shadow(clip, area.grow(-blur_px), *blur, *color);
        }
        Shape::Icon { mask, color } => strip.mask(clip, area.x0, area.y0, mask, *color),
        Shape::Ring { ring, color } => ring.draw(strip, clip, *color),
        Shape::Picture { picture } => picture.draw(strip, clip, area),
        Shape::Text { text, x, y, fade } => {
            let near = strip.area.grow(text.size.ceil() as i32 * 2);
            for g in &text.glyphs {
                let (gx, gy) = (x + g.x, y + g.y.round() as i32);
                if gx < near.x0 as f32 || gx > near.x1 as f32 || gy < near.y0 || gy > near.y1 {
                    continue;
                }
                let (mask, column) = studio.glyphs.at(&studio.fonts, g.font, g.id, text.size, gx);
                strip.mask(clip, column, gy, &mask, g.ink.of(palette).fade(*fade));
            }
        }
        Shape::Open { .. } | Shape::Close => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::NIGHT;

    const ALL: Px = Px::new(0, 0, 100, 60);

    fn fill(area: Px, color: Color) -> Item {
        Item { area, clip: ALL, shape: Shape::Fill { color, radius: 0.0, corners: Corners::default() } }
    }

    fn render(scene: &Scene, area: Px, into: &mut [u32]) {
        scene.paint(&mut Studio::new(), &NIGHT, area, |y, x, row| {
            let at = (y * 100 + x) as usize;
            into[at..at + row.len()].copy_from_slice(row);
        });
    }

    #[test]
    fn redrawing_only_the_damage_gives_the_new_picture() {
        let ground = fill(ALL, Color::rgba(20, 20, 20, 255));
        let a = Scene::new(ALL, vec![ground.clone(), fill(Px::new(5, 5, 20, 20), Color::rgba(200, 0, 0, 128))]);
        let b = Scene::new(ALL, vec![ground, fill(Px::new(12, 5, 27, 20), Color::rgba(200, 0, 0, 128))]);
        let (mut screen, mut fresh) = (vec![0; 6000], vec![0; 6000]);
        render(&a, ALL, &mut screen);
        let damage = b.damage_since(&a);
        assert!(damage.area() < 1000);
        damage.rects().iter().for_each(|r| render(&b, *r, &mut screen));
        render(&b, ALL, &mut fresh);
        assert_eq!(screen, fresh);
        assert!(b.damage_since(&b).is_empty());
    }

    #[test]
    fn a_changed_order_is_noticed() {
        let (a, b) = (fill(Px::new(0, 0, 9, 9), NIGHT.red), fill(Px::new(4, 4, 12, 12), NIGHT.green));
        let one = Scene::new(ALL, vec![a.clone(), b.clone()]);
        let two = Scene::new(ALL, vec![b, a]);
        assert_eq!(two.damage_since(&one).area(), ALL.area());
    }

    #[test]
    fn a_layer_elsewhere_does_no_harm() {
        let corner = Px::new(80, 0, 95, 10);
        let layer = |shape| Item { area: corner, clip: corner, shape };
        let open = Shape::Open { opacity: 255, radius: 4.0, corners: Corners::ALL };
        let scene =
            Scene::new(ALL, vec![fill(ALL, NIGHT.base), layer(open), fill(corner, NIGHT.red), layer(Shape::Close)]);
        let mut p = vec![0; 6000];
        render(&scene, Px::new(2, 20, 30, 60), &mut p);
        render(&scene, Px::new(2, 2, 30, 8), &mut p);
        assert_eq!(p[20 * 100 + 2], p[3 * 100 + 29]);
    }

    #[test]
    fn a_layer_fades_as_one_piece() {
        let white = Color::rgba(255, 255, 255, 255);
        let layer = |shape| Item { area: ALL, clip: ALL, shape };
        let items = vec![
            fill(ALL, Color::rgba(0, 0, 0, 255)),
            layer(Shape::Open { opacity: 128, radius: 0.0, corners: Corners::default() }),
            fill(Px::new(0, 0, 50, 60), white),
            fill(Px::new(25, 0, 75, 60), white),
            layer(Shape::Close),
        ];
        let mut p = vec![0; 6000];
        render(&Scene::new(ALL, items), ALL, &mut p);
        assert_eq!(p[10], p[30], "where the two overlap is as bright as elsewhere");
        assert_eq!(p[10] & 255, 128);
        assert_eq!(p[90] & 255, 0);
    }
}
