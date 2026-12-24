//! What a view may know about the world it is drawn in.

use crate::{
    lang::{Lang, Tongue, Words},
    look::Design,
    tokens::{Mood, Palette, RING_TURN_SECONDS},
};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    sync::Arc,
};

/// The name of something that keeps a state between frames: focus, caret, scroll position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Id(pub(crate) u64);

impl Id {
    /// A name made of words.
    pub fn new(name: &str) -> Self {
        let mut h = std::hash::DefaultHasher::new();
        name.hash(&mut h);
        Self(h.finish() | 1)
    }

    pub(crate) fn child(self, n: usize) -> Self {
        let mut h = std::hash::DefaultHasher::new();
        (self.0, n).hash(&mut h);
        Self(h.finish() | 1)
    }
}

impl From<&str> for Id {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

#[derive(Clone, Copy, Debug)]
struct Ease {
    from: f32,
    to: f32,
    start: f64,
    time: f64,
}

impl Ease {
    fn at(&self, now: f64) -> f32 {
        let t = ((now - self.start) / self.time.max(1.0)).clamp(0.0, 1.0) as f32;
        self.from + (self.to - self.from) * (1.0 - (1.0 - t).powi(3))
    }

    fn done(&self, now: f64) -> bool {
        now >= self.start + self.time
    }
}

/// Size, colours, language and time of the screen a view is made for.
#[derive(Debug)]
pub struct Env {
    /// Width of the screen in logical units.
    pub width: f32,
    /// Height of the screen in logical units.
    pub height: f32,
    /// Device pixels per logical unit.
    pub scale: f32,
    /// The language on screen.
    pub lang: Lang,
    /// Night, day or approval.
    pub mood: Mood,
    /// The person asked for less motion: nothing travels, changes are immediate.
    pub still: bool,
    /// Milliseconds since the screen was opened.
    pub now: f64,
    /// Caps Lock is on. Right from the first picture on, also when it was switched on long before.
    /// [`caps_lock`](crate::caps_lock) says it to the person.
    pub caps: bool,
    /// The keyboard layout in short form (`TR`), empty when unknown.
    pub layout: String,
    /// Whether anybody can type. `false` when no keyboard is plugged in, or none that counts here.
    pub keyboard: bool,
    pub(crate) tongue: Option<Arc<Tongue>>,
    /// The design of the person, in a window of their session and nowhere else.
    design: Option<Box<Design>>,
    /// What the program said about motion; the design may want less.
    wants_still: bool,
    pub(crate) focus: Option<Id>,
    pub(crate) hover: Option<Id>,
    pub(crate) down: Option<Id>,
    pub(crate) held: Option<(Id, f32)>,
    pub(crate) read: HashSet<Id>,
    eases: RefCell<HashMap<Id, Ease>>,
    pub(crate) next: Cell<f64>,
}

impl Env {
    pub(crate) fn new(lang: Lang, mood: Mood, still: bool) -> Self {
        Self {
            width: 0.0,
            height: 0.0,
            scale: 1.0,
            lang,
            mood,
            still,
            now: 0.0,
            caps: false,
            layout: String::new(),
            keyboard: true,
            tongue: None,
            design: None,
            wants_still: still,
            focus: None,
            hover: None,
            down: None,
            held: None,
            read: HashSet::new(),
            eases: RefCell::default(),
            next: Cell::new(f64::INFINITY),
        }
    }

    /// The colours in use: Hale's own, or in a window those of the person's design.
    pub fn palette(&self) -> &Palette {
        match (self.design(), self.mood) {
            (Some(d), Mood::Night) => &d.night,
            (Some(d), Mood::Day) => &d.day,
            _ => self.mood.palette(),
        }
    }

    /// The design to follow. What asks for an approval looks like Hale in a window too.
    fn design(&self) -> Option<&Design> {
        self.design.as_deref().filter(|_| self.mood != Mood::Approval)
    }

    pub(crate) fn follow(&mut self, design: Option<Design>) {
        self.design = design.map(Box::new);
        self.set_still(self.wants_still);
    }

    pub(crate) fn set_still(&mut self, still: bool) {
        self.wants_still = still;
        self.still = still || self.design().is_some_and(Design::still);
    }

    pub(crate) fn set_mood(&mut self, mood: Mood) {
        self.mood = mood;
        self.set_still(self.wants_still);
    }

    /// The radius of the corners of something whose shorter side is `side`.
    pub(crate) fn round(&self, radius: f32, side: f32) -> f32 {
        self.design().map_or(radius, |d| d.round(radius, side))
    }

    /// The words as they are shown: in a third language when one is set and English is on screen.
    pub fn say<'a>(&self, words: &'a Words) -> Cow<'a, str> {
        let text = words.get(self.lang);
        match &self.tongue {
            Some(tongue) if self.lang == Lang::En && words.tr == words.en => tongue.say(text),
            Some(tongue) if self.lang == Lang::En => tongue.sentence(text),
            _ => text.into(),
        }
    }

    /// A small screen, such as 1366x768: use the smaller of two sizes.
    pub fn compact(&self) -> bool {
        self.height < 880.0 || self.width < 1500.0
    }

    /// `small` on a small screen, `large` otherwise.
    pub fn pick<T>(&self, small: T, large: T) -> T {
        if self.compact() { small } else { large }
    }

    /// Distance between the content and the left and right edge.
    pub fn margin(&self) -> f32 {
        self.pick(64.0, 120.0)
    }

    /// Whether the component with this name has the focus.
    pub fn focused(&self, id: impl Into<Id>) -> bool {
        self.focus == Some(id.into())
    }

    /// How far a key or button is held on an action made with `hold`, 0 to 1.
    pub fn held(&self, id: impl Into<Id>) -> f32 {
        let id = id.into();
        self.held.filter(|h| h.0 == id).map_or(0.0, |h| h.1)
    }

    /// Whether the end of a [`scroll`](crate::scroll) area was on screen at least once since it has this
    /// name, and with several screens on all of them at once. True as well when everything fits. For pages
    /// where nothing may be overlooked.
    pub fn read_to_end(&self, id: impl Into<Id>) -> bool {
        self.read.contains(&id.into())
    }

    /// Asks for another frame in `ms`. Views that move on their own call this every time.
    pub fn again_in(&self, ms: f64) {
        self.next.set(self.next.get().min(self.now + ms));
    }

    /// Moves a number smoothly: returns where `name` is now on its way to `target`.
    /// The first time it is asked for, it starts at `from`.
    pub fn ease(&self, name: impl Into<Id>, from: f32, target: f32, ms: f32) -> f32 {
        if self.still {
            return target;
        }
        let ms = self.design().map_or(ms, |d| d.time(ms));
        let mut all = self.eases.borrow_mut();
        let e = all.entry(name.into()).or_insert(Ease { from, to: from, start: self.now, time: 0.0 });
        if e.to != target {
            *e = Ease { from: e.at(self.now), to: target, start: self.now, time: f64::from(ms) };
        }
        if ms <= 0.0 {
            *e = Ease { from: target, to: target, start: self.now, time: 0.0 };
        }
        if !e.done(self.now) {
            self.again_in(FRAME);
        }
        e.at(self.now)
    }

    /// Forgets where `name` was, so its next `ease` starts anew.
    pub fn forget(&self, name: impl Into<Id>) {
        self.eases.borrow_mut().remove(&name.into());
    }

    /// How far a working ring of this size has turned, in degrees. Small rings need fewer frames.
    pub(crate) fn turn(&self, size: f32) -> f32 {
        if self.still {
            return 0.0;
        }
        let seconds = f64::from(RING_TURN_SECONDS);
        let edge = std::f64::consts::PI * f64::from(size * self.scale) / (seconds * 1000.0);
        self.again_in((1.2 / edge.max(1e-6)).clamp(FRAME, 50.0));
        ((self.now / 1000.0 / seconds).fract() * 360.0) as f32
    }
}

/// One frame at 60 Hz, in milliseconds.
pub(crate) const FRAME: f64 = 1000.0 / 60.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_reaches_its_target_and_then_rests() {
        let mut env = Env::new(Lang::Tr, Mood::Night, false);
        assert_eq!(env.ease("line", 2.0, 4.0, 100.0), 2.0);
        assert!(env.next.get() < 20.0);
        env.now = 50.0;
        let half = env.ease("line", 2.0, 4.0, 100.0);
        assert!(half > 3.0 && half < 4.0);
        env.now = 101.0;
        env.next.set(f64::INFINITY);
        assert_eq!(env.ease("line", 2.0, 4.0, 100.0), 4.0);
        assert_eq!(env.next.get(), f64::INFINITY, "nothing moves at rest");
    }

    #[test]
    fn less_motion_means_no_frames() {
        let env = Env::new(Lang::Tr, Mood::Night, true);
        assert_eq!(env.ease("a", 0.0, 1.0, 400.0), 1.0);
        assert_eq!(env.turn(440.0), 0.0);
        assert_eq!(env.next.get(), f64::INFINITY);
    }
}
