//! The approval screen of Hale, outside the desktop.
//!
//! Two programs belong to it. `hale-approve` runs all the time: it only waits for Ctrl+Alt+Shift+Esc on a
//! real keyboard, or for a word from the system service, and needs next to no memory. When it is time it
//! starts `hale-approve-screen`, which takes a terminal of its own, shows what is waiting, and ends. If
//! that one crashes or hangs, the first brings the desktop back.
//!
//! * [`keeper`]: the part that waits
//! * [`chord`]: the four keys
//! * [`flow`]: which request is on the screen and what happens to it
//! * [`page`]: what the screen can show
//! * [`view`]: how that looks
//! * [`wire`]: the lines to and from the system service
//! * [`rival`]: a program that keeps the monitors to itself
//! * [`system`]: clock, password check and the socket
//! * [`pam`]: the password check itself

pub mod chord;
pub mod flow;
pub mod keeper;
pub mod page;
pub mod pam;
pub mod plain;
pub mod rival;
pub mod system;
pub mod view;
pub mod wire;
