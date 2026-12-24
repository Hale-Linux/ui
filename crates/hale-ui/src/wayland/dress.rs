//! What a window wears: the design of the person whose desktop it is on. An overlay asks for passwords, so
//! it wears nothing of theirs: a file that any of their programs can write must not change how it looks.

use super::Surface;
use crate::{
    app::App,
    engine::Engine,
    look::{Design, Watch, find},
    mail::Sender,
    text::Faces,
};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{os::fd::BorrowedFd, thread};

type Families = [Option<String>; 3];

/// The first picture waits so long for the fonts, in nanoseconds. Usually they are found much sooner.
const PATIENCE: i64 = 200_000_000;

pub(super) struct Dress {
    watch: Option<Watch>,
    design: Option<Design>,
    smallest: (f32, f32),
    /// The families that were looked for last.
    families: Families,
    found: Sender<(Families, Faces)>,
}

impl Dress {
    pub fn of(surface: &Surface) -> Self {
        let (watch, smallest) = match surface {
            Surface::Window { smallest, .. } => (Watch::of_the_person(), (smallest.0 as f32, smallest.1 as f32)),
            Surface::Overlay { .. } => (None, (1.0, 1.0)),
        };
        Self { watch, design: None, smallest, families: Families::default(), found: Sender::new() }
    }

    /// Before the first picture.
    pub fn put_on<A: App>(&mut self, engine: &mut Engine<A>) {
        if self.watch.is_none() {
            return;
        }
        self.wear(engine);
        if self.families != Families::default() {
            let limit = Timespec { tv_sec: 0, tv_nsec: PATIENCE };
            let _ = poll(&mut [PollFd::from_borrowed_fd(self.found.bell(), PollFlags::IN)], Some(&limit));
            self.take_fonts(engine);
        }
    }

    /// One of the [`ears`](Dress::ears) heard something.
    pub fn look_again<A: App>(&mut self, engine: &mut Engine<A>) {
        if self.watch.as_mut().is_some_and(Watch::changed) {
            self.wear(engine);
        }
        self.take_fonts(engine);
    }

    /// Readable when [`look_again`](Dress::look_again) should be called.
    pub fn ears(&self) -> Vec<BorrowedFd<'_>> {
        self.watch.iter().flat_map(|w| [w.ear(), self.found.bell()]).collect()
    }

    /// How much larger the page is than the desktop alone would make it.
    pub fn zoom(&self, room: (f32, f32)) -> f32 {
        self.design.as_ref().map_or(1.0, |d| d.zoom(room, self.smallest))
    }

    fn wear<A: App>(&mut self, engine: &mut Engine<A>) {
        self.design = self.watch.as_ref().and_then(Watch::design);
        engine.follow(self.design.clone());
        let families = self.design.as_ref().map(|d| d.families.clone()).unwrap_or_default();
        if families == self.families {
            return;
        }
        self.families = families.clone();
        if families == Families::default() {
            engine.set_faces(&Faces::default());
            return;
        }
        let found = self.found.clone();
        thread::spawn(move || {
            let faces = find(&families);
            found.send((families, faces));
        });
    }

    fn take_fonts<A: App>(&mut self, engine: &mut Engine<A>) {
        for (families, faces) in self.found.take() {
            // The design may have changed again in the meantime.
            if families == self.families {
                engine.set_faces(&faces);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_window_follows_the_person() {
        let window =
            Surface::Window { title: String::new(), app_id: String::new(), size: (800, 600), smallest: (600, 460) };
        assert!(Dress::of(&window).watch.is_some());
        let overlay = Dress::of(&Surface::Overlay { name: "hale-auth".into() });
        assert!(overlay.watch.is_none() && overlay.ears().is_empty());
        assert_eq!(overlay.zoom((4000.0, 3000.0)), 1.0);
    }
}
