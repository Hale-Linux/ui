//! Text: the embedded faces, shaping and line breaking, and the glyph masks.

mod fonts;
mod glyphs;
mod shape;

pub use fonts::Face;
pub(crate) use fonts::{Faces, FontFile, Fonts};
pub(crate) use glyphs::{Glyphs, Mask, Pixels};
pub(crate) use shape::{Shaped, Shaper, TextAlign, TextKey};
