//! The monitors and the terminal they belong to.

use super::{access::Access, card, card::Card, output::Output, sys, vt::Vt};
use rustix::io::write;
use std::{
    io,
    mem::take,
    os::fd::BorrowedFd,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{JoinHandle, sleep},
    time::{Duration, Instant},
};

/// How long the program from before has to let go of a monitor by itself, …
const LET_GO: Duration = Duration::from_millis(300);
/// … how often it is looked for after that, …
const LOOK: Duration = Duration::from_millis(150);
/// … and when it is given up.
const GIVE_UP: Duration = Duration::from_secs(4);

/// The monitors and the terminal. Dropping it gives them back without a flash of text in between.
pub(super) struct Display {
    pub outputs: Vec<Output>,
    /// The card each output hangs on.
    pub on: Vec<usize>,
    pub cards: Vec<Card>,
    pub vt: Option<Vt>,
    /// Deals with a program that keeps the monitors, see [`Setup::evict`](super::Setup::evict).
    pub evict: Option<fn(&Path, Duration)>,
    /// How devices are opened.
    pub access: Access,
    // Last, because the kernel asks by signal whether the terminal may be switched.
    signals: Option<sys::Signals>,
}

/// What is left of a display after its program ended.
pub(super) struct Picture {
    outputs: Vec<Output>,
    on: Vec<usize>,
    cards: Vec<Card>,
    /// Answers the kernel when somebody wants another terminal.
    helper: Option<(Arc<AtomicBool>, JoinHandle<()>)>,
    vt: Option<Vt>,
    signals: sys::Signals,
}

impl Display {
    pub fn new(vt: Option<Vt>, access: Access, signals: sys::Signals) -> Self {
        Self { outputs: Vec::new(), on: Vec::new(), cards: Vec::new(), vt, evict: None, access, signals: Some(signals) }
    }

    pub fn signals(&self) -> &sys::Signals {
        self.signals.as_ref().expect("they are only taken at the very end")
    }

    /// What happened to the display since the last call: [`sys::RELEASE`], [`sys::ACQUIRE`], [`sys::END`].
    pub fn news(&self) -> u8 {
        let got = self.signals().take();
        #[cfg(feature = "seat")]
        if let Some(session) = &self.access.session {
            let (left, came) = session.news();
            return got | if left { sys::RELEASE } else { 0 } | if came { sys::ACQUIRE } else { 0 };
        }
        got
    }

    /// What to wait on besides the signals.
    pub fn bell(&self) -> Option<BorrowedFd<'_>> {
        #[cfg(feature = "seat")]
        return self.access.session.as_ref().and_then(|s| s.bell());
        #[cfg(not(feature = "seat"))]
        None
    }

    /// Whether our terminal is the one in front, or there is none.
    pub fn is_in_front(&self) -> bool {
        #[cfg(feature = "seat")]
        if let Some(session) = &self.access.session {
            return session.is_active();
        }
        self.vt.as_ref().is_none_or(|v| super::active_terminal() == Some(v.number()))
    }

    /// Brings another terminal to the front.
    pub fn go_to(&self, terminal: u16) {
        #[cfg(feature = "seat")]
        if let Some(session) = &self.access.session {
            session.go_to(terminal);
        }
        if let Some(vt) = &self.vt {
            vt.go_to(terminal);
        }
    }

    /// We have let go of everything: somebody else may have the display.
    pub fn allow_leave(&self) {
        #[cfg(feature = "seat")]
        if let Some(session) = &self.access.session {
            session.allow_leave();
        }
        if let Some(vt) = &self.vt {
            vt.allow_leave();
        }
    }

    /// Leaves the picture where it is and everything else to the next program.
    pub fn linger(mut self) -> Picture {
        #[cfg(feature = "seat")]
        if self.access.session.is_some() {
            super::vt::text_behind();
            for (o, card) in self.outputs.iter_mut().zip(&self.on) {
                if let Err(e) = o.show(&self.cards[*card]) {
                    eprintln!("display: the last picture does not stay: {e}");
                }
            }
        }
        self.cards.iter().for_each(Card::leave);
        #[cfg(feature = "seat")]
        if let Some(session) = &self.access.session {
            session.close();
        }
        let mut signals = self.signals.take().expect("this is the very end");
        signals.only_terminal();
        let mut vt = self.vt.take();
        vt.iter_mut().for_each(Vt::unlock);
        let stop = Arc::new(AtomicBool::new(false));
        let helper = vt.as_ref().map(|vt| vt.stand_aside(signals.bell(), stop.clone())).transpose();
        let helper = helper.unwrap_or_else(|e| {
            // Better no picture than a terminal that nobody can leave.
            eprintln!("display: the picture cannot stay: {e}");
            vt = None;
            None
        });
        let (outputs, on, cards) = (take(&mut self.outputs), take(&mut self.on), take(&mut self.cards));
        Picture { outputs, on, cards, helper: helper.map(|h| (stop, h)), vt, signals }
    }

    fn free(&mut self) {
        for (o, card) in self.outputs.iter_mut().zip(&self.on) {
            o.free(&self.cards[*card]);
        }
        self.outputs.clear();
        self.on.clear();
    }

    /// Becomes the one program that may draw on a card.
    fn claim(&self, card: &Card) -> io::Result<()> {
        let start = Instant::now();
        let mut next = LET_GO;
        loop {
            let Err(e) = card.take() else { return Ok(()) };
            let waited = start.elapsed();
            let Some(evict) = self.evict.filter(|_| is_held(&e) && waited < GIVE_UP) else { return Err(e) };
            if waited >= next {
                evict(card.path(), waited);
                next = waited + LOOK;
            }
            // Somebody else may be waiting for the moment in which the program that was ended lets go.
            sleep(Duration::from_millis(if waited < LET_GO { 10 } else { 1 }));
        }
    }

    /// Opens the cards and lights up every monitor. Without `at_once`, those that are on already change
    /// when the first picture is ready.
    pub fn light(&mut self, keep: bool, forced: Option<f32>, at_once: bool) -> io::Result<()> {
        self.free();
        self.cards = Card::all(&self.access);
        let mut last = io::Error::from(io::ErrorKind::NotFound);
        for (i, card) in self.cards.iter().enumerate() {
            if let Err(e) = self.claim(card) {
                last = e;
                continue;
            }
            for plan in card.plans(keep)? {
                let (w, h) = plan.mode.size();
                let scale = forced.unwrap_or_else(|| card::scale(w.into(), h.into(), plan.mm));
                let name = plan.name.clone();
                match Output::new(card, plan, scale, at_once) {
                    Ok(output) => {
                        self.outputs.push(output);
                        self.on.push(i);
                    }
                    Err(e) => {
                        eprintln!("display: {name} {w}x{h} on {} does not work: {e}", card.driver());
                        last = e;
                    }
                }
            }
        }
        if self.outputs.is_empty() { Err(last) } else { Ok(()) }
    }
}

/// Whether an error means that another program has the monitors.
pub(super) fn is_held(e: &io::Error) -> bool {
    e.kind() == io::ErrorKind::ResourceBusy
}

impl Picture {
    /// Whether every monitor shows something else by now.
    pub fn is_gone(&self) -> bool {
        self.outputs.iter().zip(&self.on).all(|(o, card)| o.is_taken_over(&self.cards[*card]))
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        if let Some((stop, helper)) = self.helper.take() {
            stop.store(true, Ordering::SeqCst);
            let _ = write(self.signals.bell(), &1u64.to_ne_bytes());
            let _ = helper.join();
        }
        self.vt = None;
        for (o, card) in self.outputs.iter_mut().zip(&self.on) {
            o.free(&self.cards[*card]);
        }
    }
}

impl Drop for Display {
    fn drop(&mut self) {
        // Let go of the monitors first, so that the next program can have them the moment it is in front.
        self.cards.iter().for_each(Card::leave);
        self.vt = None;
        self.free();
    }
}
