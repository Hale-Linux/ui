//! The components. Each is a small builder that turns into a [`Node`](crate::Node).

/// The radius of buttons and of the grounds of rows in a window. It follows the design of the person.
pub const ROUNDED: f32 = 8.0;

/// How far the ground of a [`flush`](Choice::flush) row lies outside its words. Give the row that much more
/// room on both sides, and its words stand under the words above it.
pub const REACH: f32 = 14.0;

mod choice;
mod disk;
mod field;
mod horizon;
mod note;
mod page;
mod press;
mod progress;
mod ring;
mod sheet;
mod steps;
mod toggle;
mod words;

pub use choice::{Choice, Item, choice, choices, item};
pub use disk::{Segment, disk_bar, segment};
pub use field::{Field, caps_lock, field, password};
pub use horizon::{Horizon, horizon};
pub use note::{Tone, note};
pub use page::{Page, page};
pub use press::{Action, KeyCap, Link, action, icon, key_cap, link};
pub use progress::{Progress, progress};
pub use ring::{Ring, ring, state_word};
pub use sheet::{Sheet, sheet};
pub use steps::{Step, step, steps};
pub use toggle::{Toggle, toggle};
pub use words::{Text, heading, rule, text};
