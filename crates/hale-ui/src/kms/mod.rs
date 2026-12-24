//! The back end that talks to the display hardware itself.
//!
//! [`run`] takes the display, shows a program until it ends and gives everything back: the keyboards,
//! the monitors, the terminal. That also happens when the program panics. When the process is killed the
//! kernel lets go of keyboards and monitors, but not of the terminal; a supervisor calls
//! [`give_back`] for that.
//!
//! Monitors do not go dark on the way: the picture from before stays until the first page is drawn, and
//! the last page stays until the next program draws.

mod access;
mod card;
mod display;
pub mod evdev;
mod keys;
#[cfg(feature = "pointer")]
mod mice;
mod output;
// Without the feature there is no pointer to move, but the outputs still know how to draw one.
#[cfg_attr(not(feature = "pointer"), allow(dead_code))]
mod pointer;
mod seat;
#[cfg(feature = "seat")]
mod session;
mod sys;
mod trust;
mod uevent;
mod vt;

use crate::{app::App, engine::Options};
use std::{io, path::Path, time::Duration};

pub use trust::Doubt;
pub use uevent::{Uevent, Uevents};
pub use vt::{active as active_terminal, allow_switching, give_back};

/// Which virtual terminal the program runs on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Terminal {
    /// Takes a free one and goes back to the old one at the end.
    #[default]
    New,
    /// This one, for instance because the service manager prepared it.
    Number(u16),
    /// None at all: early in the boot, or on a system without them.
    None,
    /// The one of the login session this program belongs to. The seat manager (systemd-logind) opens
    /// the display, the keyboards and the mice for it, so the program needs no rights of its own: this
    /// is the way for a login screen.
    #[cfg(feature = "seat")]
    Session,
}

/// How a program takes the display.
#[derive(Clone, Debug)]
pub struct Setup {
    /// Which virtual terminal it runs on.
    pub terminal: Terminal,
    /// The keyboard layout as xkb knows it: `tr`, or several as `tr,us`.
    pub layout: String,
    /// Its variant, may be empty: `f`.
    pub variant: String,
    /// Mouse and touchpad, with a pointer.
    pub pointer: bool,
    /// Take the keyboards away from all other programs.
    pub grab: bool,
    /// Listen only to keyboards with a person's hand behind them, not to those that programs make up or may
    /// write to: see [`Doubt`].
    pub physical_only: bool,
    /// The number pad writes digits even while Num Lock is off, for a screen on which one only writes: nobody sees
    /// in a password that the digits are missing.
    pub digits: bool,
    /// Leave monitors in the mode they are in, so that they do not go black in between.
    pub keep_mode: bool,
    /// End when somebody switches to another terminal, or when no monitor has worked for as long as
    /// `patience`. Otherwise the program sleeps until it has the display again.
    pub end_when_left: bool,
    /// Ctrl+Alt+F1 to F12 switch terminals.
    pub switch_keys: bool,
    /// Nobody can switch to another terminal before the program ends, no key and no other program. This lock
    /// outlives a program that is killed, so only a program that is watched over may ask for it: see
    /// [`allow_switching`].
    pub stay_in_front: bool,
    /// The terminal that comes to the front at the end. Without a number that is the one in front at the start.
    pub back_to: Option<u16>,
    /// Called with the path of a display device, and the time it has been waited for, when another program
    /// still holds its monitors 300 ms after the terminal is ours, and then again and again for four seconds:
    /// whoever may open the device can take them in the moment between two terminals. This is the place to end
    /// that program. When it does not help, [`run`] returns the error at once. `None`: only wait, for as long
    /// as `patience`.
    pub evict: Option<fn(&Path, Duration)>,
    /// How long to wait for a display, for instance while its driver is still loading. `None`: for ever.
    pub patience: Option<Duration>,
    /// Switch the monitors off after so long without a touch. The next key only switches them on.
    pub sleep_after: Option<Duration>,
    /// Size of everything, instead of what fits the monitor.
    pub scale: Option<f32>,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            terminal: Terminal::New,
            layout: "tr".to_owned(),
            variant: String::new(),
            pointer: cfg!(feature = "pointer"),
            grab: false,
            physical_only: false,
            digits: false,
            keep_mode: false,
            end_when_left: false,
            switch_keys: true,
            stay_in_front: false,
            back_to: None,
            evict: None,
            patience: Some(Duration::from_secs(20)),
            sleep_after: None,
            scale: None,
        }
    }
}

/// What [`run`] returns when the program was stopped from outside: 128 and the number of SIGTERM.
pub const STOPPED: i32 = 143;

/// What [`run`] returns when somebody switched to another terminal and [`Setup::end_when_left`] is set.
pub const LEFT: i32 = 144;

/// Shows a program on the display until it quits, and returns its exit code.
///
/// Needs to run as root: it opens the display, the keyboards and a terminal. With
/// `Terminal::Session` the seat manager does that instead.
pub fn run<A: App>(app: A, options: Options, setup: Setup) -> io::Result<i32> {
    seat::Seat::open(app, options, setup)?.run().map(|(code, _)| code)
}

/// Like [`run`], but the last picture stays on the monitors until the returned value is dropped. That
/// closes the gap between a login screen and the desktop it starts: drop it once the desktop draws.
///
/// The next program may take over the same terminal or switch to another one. When neither has happened
/// by the time the value is dropped, the old terminal comes back as after [`run`].
pub fn run_and_stay<A: App>(app: A, options: Options, setup: Setup) -> io::Result<(i32, Stay)> {
    let (code, display) = seat::Seat::open(app, options, setup)?.run()?;
    Ok((code, Stay(display.linger())))
}

/// Keeps a picture on the monitors after its program ended.
pub struct Stay(display::Picture);

impl Stay {
    /// Whether another program has drawn over the picture on every monitor.
    pub fn is_gone(&self) -> bool {
        self.0.is_gone()
    }
}
