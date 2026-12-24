//! Letters as coverage masks, kept for as long as they are in use.

use super::fonts::Fonts;
use std::{collections::HashMap, rc::Rc};
use swash::{
    scale::{Render, ScaleContext, Source, StrikeWith, image::Content},
    zeno::{Format, Vector},
};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Pixels {
    /// One byte per pixel, how much of it is covered.
    Cover(Vec<u8>),
    /// RGBA, for coloured signs.
    Color(Vec<u8>),
}

/// A small picture relative to a point: a letter relative to its place on the baseline.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Mask {
    pub left: i32,
    /// Distance from the baseline up to the first row.
    pub top: i32,
    pub w: i32,
    pub h: i32,
    pub pixels: Pixels,
}

/// Steps between two horizontal positions of a letter: a quarter pixel cannot be seen.
const STEPS: f32 = 4.0;
const LIMIT: usize = 1 << 20;

pub(crate) struct Glyphs {
    context: ScaleContext,
    kept: HashMap<(u16, u16, u32, u8), Rc<Mask>>,
    bytes: usize,
}

impl Glyphs {
    pub fn new() -> Self {
        Self { context: ScaleContext::with_max_entries(8), kept: HashMap::new(), bytes: 0 }
    }

    /// The mask of a letter at `x`, and the pixel column it belongs to.
    pub fn at(&mut self, fonts: &Fonts, font: u16, id: u16, size: f32, x: f32) -> (Rc<Mask>, i32) {
        let quarter = (x * STEPS).round();
        let (column, sub) = ((quarter / STEPS).floor(), quarter.rem_euclid(STEPS) as u8);
        let key = (font, id, (size * 64.0) as u32, sub);
        if let Some(m) = self.kept.get(&key) {
            return (m.clone(), column as i32);
        }
        if self.bytes > LIMIT {
            self.kept.clear();
            self.bytes = 0;
        }
        let mut scaler =
            self.context.builder(fonts.get(font)).size(size).hint(false).normalized_coords(fonts.cut(font)).build();
        let image = Render::new(&[Source::ColorOutline(0), Source::ColorBitmap(StrikeWith::BestFit), Source::Outline])
            .format(Format::Alpha)
            .offset(Vector::new(f32::from(sub) / STEPS, 0.0))
            .render(&mut scaler, id);
        let mask = Rc::new(match image {
            Some(i) => Mask {
                left: i.placement.left,
                top: i.placement.top,
                w: i.placement.width as i32,
                h: i.placement.height as i32,
                pixels: if i.content == Content::Color { Pixels::Color(i.data) } else { Pixels::Cover(i.data) },
            },
            None => Mask { left: 0, top: 0, w: 0, h: 0, pixels: Pixels::Cover(Vec::new()) },
        });
        self.bytes += (mask.w * mask.h) as usize + 64;
        self.kept.insert(key, mask.clone());
        (mask, column as i32)
    }
}
