//! The login screen of Hale, for greetd.
//!
//! greetd starts [`keeper`] as the user `greetd`. It keeps one process alive that draws the
//! [`screen`], and makes way for the login screen of KDE when nothing can be drawn. The screen talks to
//! greetd through [`wire`]; greetd talks to PAM and starts the desktop with [`desktop`] as the person
//! who logged in.

pub mod desktop;
mod faces;
pub mod journal;
pub mod keeper;
pub mod people;
pub mod place;
pub mod screen;
pub mod system;
pub mod talk;
pub mod view;
pub mod wire;
