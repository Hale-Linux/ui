//! Drawing into strips of pixels. Everything is computed on the processor, the same way on every
//! back end. Pixels are premultiplied ARGB, blending happens in sRGB like in a browser.

mod icon;
mod ring;
mod strip;

pub use icon::Icon;
pub(crate) use icon::Icons;
pub(crate) use ring::RingShape;
pub use ring::RingState;
pub(crate) use strip::{Corners, Strip, over, premultiplied, scale};
