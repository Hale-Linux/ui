//! What the screen can show.

use crate::wire::{Locked, Needs, Pending};
use hale_ui::{Secret, Words};

/// Where the person is with the page on the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Typing the password.
    Password {
        /// What is typed.
        typed: Secret,
        /// It can be read.
        shown: bool,
        /// What was wrong with the last one.
        wrong: Words,
    },
    /// The password, so many letters long, is being checked.
    Checking(usize),
    /// The key can be held.
    Hold,
}

impl Step {
    pub(crate) fn typing(wrong: Words) -> Self {
        Step::Password { typed: Secret::default(), shown: false, wrong }
    }
}

/// The request on the screen.
#[derive(Clone, Debug)]
pub struct Asking {
    /// Exactly what is shown.
    pub item: Pending,
    /// What comes next.
    pub step: Step,
    /// The password was right for this very request.
    pub proven: bool,
    /// It is not the same any more as a moment ago.
    pub changed: bool,
}

impl Asking {
    pub(crate) fn new(item: Pending, changed: bool) -> Self {
        let step = match item.needs {
            Needs::Hold => Step::Hold,
            Needs::Password => Step::typing(Words::default()),
        };
        Self { item, step, proven: false, changed }
    }
}

/// Requests behind a locked session: only how many there are, until the password was right.
#[derive(Clone, Debug)]
pub struct Closed {
    /// Whose session it is, and how many wait.
    pub locked: Locked,
    /// Typing the password, or waiting for its check.
    pub step: Step,
}

impl Closed {
    pub(crate) fn new(locked: Locked) -> Self {
        Self { locked, step: Step::typing(Words::default()) }
    }
}

/// How something ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Approved.
    Yes,
    /// Refused; nothing changed.
    No,
    /// Something did not work.
    Bad,
}

/// What the screen shows.
#[derive(Clone, Debug)]
pub enum Page {
    /// The system service has not said anything yet. `true`: this takes longer than it should.
    Opening(bool),
    /// The session is locked.
    Closed(Box<Closed>),
    /// A request.
    Asking(Box<Asking>),
    /// The answer is on its way.
    Sent {
        /// The request.
        id: String,
        /// The person agreed.
        yes: bool,
    },
    /// How it ended.
    Said {
        /// Well or not.
        end: End,
        /// In a few words.
        title: Words,
        /// What else to know.
        text: Words,
        /// The screen closes even when more is waiting.
        last: bool,
    },
    /// Nothing is waiting.
    Nothing,
}

impl Page {
    /// How long it stays without a key.
    pub(crate) fn time(&self) -> Option<f64> {
        match self {
            Page::Opening(false) => Some(700.0),
            Page::Opening(true) => Some(8000.0),
            Page::Asking(_) | Page::Closed(_) => None,
            Page::Sent { .. } => Some(20_000.0),
            Page::Said { end: End::Yes, .. } => Some(1600.0),
            Page::Said { end: End::No, .. } => Some(1300.0),
            Page::Said { end: End::Bad, .. } => Some(12_000.0),
            Page::Nothing => Some(3000.0),
        }
    }

    /// Where the person is with the password, on a page that asks for one.
    pub(crate) fn step(&mut self) -> Option<&mut Step> {
        match self {
            Page::Asking(a) => Some(&mut a.step),
            Page::Closed(c) => Some(&mut c.step),
            _ => None,
        }
    }

    /// Whose password it asks for, and a name for what the password is good for: this page and no other.
    pub(crate) fn proof(&self) -> Option<(u32, String)> {
        match self {
            Page::Asking(a) => Some((a.item.uid, a.item.hash.clone())),
            Page::Closed(c) => Some((c.locked.uid, format!("the locked session of {}", c.locked.uid))),
            _ => None,
        }
    }
}
