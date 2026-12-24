//! # hale-auth
//!
//! The window that asks for the password when a program wants to change the system, in place of the
//! one KDE brings. [`agent`] stays in the session and answers polkit; for every question it opens a
//! [`window`] of its own, and only that short-lived process ever sees a password. The same window
//! answers `sudo -A` and `ssh` ([`askpass`]).

#![warn(missing_docs)]

pub mod actions;
pub mod agent;
pub mod asker;
pub mod askpass;
pub mod bus;
pub mod helper;
pub mod mood;
pub mod order;
mod view;
pub mod window;
