//! # hale-ui
//!
//! The toolkit behind every screen that Hale draws itself: the installer, the login screen, the
//! password prompt, the approval screen. One renderer on the processor, no GPU, no Qt, no GTK, the same
//! pixels on every back end:
//!
//! * [`kms`]: straight on the display hardware, with or without a virtual terminal
//! * [`wayland`]: a window or an overlay above the desktop
//! * [`headless`]: pictures in memory, for tests
//!
//! ## A program
//!
//! State lives in the program, [`App::view`] turns it into a page, [`App::update`] changes it.
//!
//! ```
//! use hale_ui::prelude::*;
//!
//! #[derive(Clone)]
//! enum Msg { Name(String), Next }
//!
//! struct Hello { name: String, greeted: bool }
//!
//! impl App for Hello {
//!     type Msg = Msg;
//!
//!     fn view(&self, env: &Env) -> Node<Msg> {
//!         let body = col![
//!             heading(t("Adın ne?", "What is your name?")).size(env.pick(44.0, 62.0)),
//!             field("name", t("Adın", "Your name"), &*self.name, Msg::Name)
//!                 .hint(t("Giriş ekranında görünür.", "Shown on the login screen."))
//!                 .width(420.0)
//!                 .autofocus(),
//!         ];
//!         let state = if self.greeted { RingState::Idle } else { RingState::Waiting };
//!         page(body.gap(40.0))
//!             .title("Hale")
//!             .horizon(horizon(state)
//!                 .word(t("Seni bekliyor", "Waiting for you"))
//!                 .right(action(t("Devam", "Continue"), Msg::Next).enabled(!self.name.is_empty())))
//!             .into()
//!     }
//!
//!     fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
//!         match msg {
//!             Msg::Name(name) => self.name = name,
//!             Msg::Next => { self.greeted = true; cx.quit(0) }
//!         }
//!     }
//! }
//!
//! // In a test: write, press Enter, look.
//! let app = Hello { name: String::new(), greeted: false };
//! let mut stage = Stage::new(app, 1366, 768, 1.0, Options::default());
//! stage.write("Işık");
//! assert!(stage.shows("Işık"));
//! stage.press(Code::Enter);
//! assert_eq!(stage.ended(), Some(0));
//! ```
//!
//! ## Rules the components keep for you
//!
//! * Colours, sizes and times come from the brand's tokens ([`Ink`], [`Mood`], [`tokens`]).
//! * Every text exists in Turkish and English ([`t`]); the language can change at any moment, and a
//!   [`Tongue`] adds a third one.
//! * Everything can be reached with Tab and the arrows, and the focus is a heavy line.
//! * Enter presses the page's one main [`action`].
//! * Nothing moves at rest, and nothing moves at all when [`Options::still`] is set.

#![warn(missing_docs)]

mod app;
mod emit;
mod engine;
mod env;
mod geom;
mod input;
pub mod lang;
mod layout;
// Without a window there is no design to follow.
#[cfg_attr(not(feature = "wayland"), allow(dead_code))]
mod look;
mod mail;
mod make;
mod node;
mod parts;
mod picture;
#[cfg(feature = "portrait")]
mod portrait;
mod raster;
mod react;
mod scene;
mod secret;
mod sky;
mod text;
pub mod tokens;
mod ui;

#[cfg(feature = "headless")]
pub mod headless;
#[cfg(any(feature = "kms", feature = "wayland"))]
mod keysym;
#[cfg(feature = "kms")]
pub mod kms;
#[cfg(feature = "wayland")]
pub mod wayland;

pub use app::{App, Cx, Request};
pub use engine::{Engine, Options};
pub use env::{Env, Id};
pub use geom::{Damage, Px, Rect};
pub use input::{Code, Event, Key, Mods, Press};
pub use lang::{Lang, Tongue, Words, same, t};
pub use mail::Sender;
pub use make::{Place, column, fade, part, picture, pressable, row, scroll, space, spring, stack};
pub use node::{Align, FILL, Justify, Length, Look, Node};
pub use parts::*;
pub use picture::Picture;
#[cfg(feature = "portrait")]
pub use portrait::Portrait;
pub use raster::{Icon, RingState};
pub use secret::Secret;
pub use sky::{Halo, day_sky_around, dithered, moon, night_edges, night_sky, night_sky_around};
pub use text::Face;
pub use tokens::{Color, Ink, Mood, Palette};

/// Everything a screen usually needs.
pub mod prelude {
    #[cfg(feature = "headless")]
    pub use crate::headless::Stage;
    pub use crate::{
        Align, App, Code, Cx, Env, FILL, Face, Icon, Ink, Justify, Key, Lang, Length, Mods, Mood, Node, Options, Place,
        Press, RingState, Secret, Sender, Tone, Words, action, caps_lock, choice, choices, col, column, disk_bar,
        field, heading, horizon, item, key_cap, link, note, page, part, password, picture, progress, ring, row, rule,
        same, scroll, segment, sheet, space, spring, stack, state_word, step, steps, t, text, toggle,
    };
}
