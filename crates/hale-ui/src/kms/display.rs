//! The monitors and the terminal they belong to.

use super::{card, card::Card, output::Output, sys, vt::Vt};
use rustix::io::write;
use std::{
    io,
    mem::take,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};

/// The monitors and the terminal. Dropping it gives them back without a flash of text in between.
pub(super) struct Display {
    pub outputs: Vec<Output>,
    /// The card each output hangs on.
    pub on: Vec<usize>,
    pub cards: Vec<Card>,
    pub vt: Option<Vt>,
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
    pub fn new(vt: Option<Vt>, signals: sys::Signals) -> Self {
        Self { outputs: Vec::new(), on: Vec::new(), cards: Vec::new(), vt, signals: Some(signals) }
    }

    pub fn signals(&self) -> &sys::Signals {
        self.signals.as_ref().expect("they are only taken at the very end")
    }

    /// Leaves the picture where it is and everything else to the next program.
    pub fn linger(mut self) -> Picture {
        self.cards.iter().for_each(Card::leave);
        let mut signals = self.signals.take().expect("this is the very end");
        signals.only_terminal();
        let mut vt = self.vt.take();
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

    /// Opens the cards and lights up every monitor. Without `at_once`, those that are on already change
    /// when the first picture is ready.
    pub fn light(&mut self, keep: bool, forced: Option<f32>, at_once: bool) -> io::Result<()> {
        self.free();
        self.cards = Card::all();
        let mut last = io::Error::from(io::ErrorKind::NotFound);
        for (i, card) in self.cards.iter().enumerate() {
            if let Err(e) = card.take() {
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
