//! The components. Each is a small builder that turns into a [`Node`](crate::Node).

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
