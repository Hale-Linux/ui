//! The monitors and the terminal they belong to.

use super::{card, card::Card, output::Output, sys, vt::Vt};
use std::io;

/// The monitors and the terminal. Dropping it gives them back without a flash of text in between.
pub(super) struct Display {
    pub outputs: Vec<Output>,
    /// The card each output hangs on.
    pub on: Vec<usize>,
    pub cards: Vec<Card>,
    pub vt: Option<Vt>,
    // Last, because the kernel asks by signal whether the terminal may be switched.
    pub signals: sys::Signals,
}

/// What is left of a display after its program ended.
pub(super) struct Picture {
    _outputs: Vec<Output>,
    _cards: Vec<Card>,
}

impl Display {
    /// Leaves the picture where it is and everything else to the next program.
    pub fn linger(mut self) -> Picture {
        self.cards.iter().for_each(Card::leave);
        if let Some(vt) = self.vt.take() {
            vt.linger();
        }
        Picture { _outputs: std::mem::take(&mut self.outputs), _cards: std::mem::take(&mut self.cards) }
    }

    fn free(&mut self) {
        for (o, card) in self.outputs.iter_mut().zip(&self.on) {
            o.free(&self.cards[*card]);
        }
        self.outputs.clear();
        self.on.clear();
    }

    /// Opens the cards and lights up every monitor.
    pub fn light(&mut self, keep: bool, forced: Option<f32>) -> io::Result<()> {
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
                match Output::new(card, plan, scale) {
                    Ok(output) => {
                        eprintln!("display: {name} {w}x{h} at {scale}, {}", card.driver());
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

impl Drop for Display {
    fn drop(&mut self) {
        // Let go of the monitors first, then switch, then take the picture away: the next program draws
        // over ours.
        self.cards.iter().for_each(Card::leave);
        self.vt = None;
        self.free();
    }
}
