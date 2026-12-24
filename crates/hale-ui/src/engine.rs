//! Runs a program: feeds it events, lays out its page and says which pixels changed. Every back end
//! is a loop around this.

use crate::{
    app::{App, Command, Cx, Request},
    emit::{Emitter, Region, What},
    env::{Env, FRAME, Id},
    geom::{Damage, Px, Rect},
    input::{Event, Press},
    lang::Lang,
    layout::{Layouter, Room},
    mail::Sender,
    scene::{Scene, Studio},
    tokens::Mood,
    ui::Ui,
};
use std::os::fd::BorrowedFd;

/// How a screen starts out.
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// The language on screen.
    pub lang: Lang,
    /// Night, day or approval.
    pub mood: Mood,
    /// No motion.
    pub still: bool,
}

pub(crate) struct Screen<M> {
    size: Px,
    scale: f32,
    pub scene: Scene,
    pub regions: Vec<Region<M>>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Hold {
    id: Id,
    since: f64,
    ms: f32,
    /// Let go too early: when, and how far it was.
    left: Option<(f64, f32)>,
    pub by_key: bool,
}

/// A running program without a screen of its own.
pub struct Engine<A: App> {
    pub(crate) app: A,
    pub(crate) env: Env,
    pub(crate) ui: Ui,
    pub(crate) studio: Studio,
    pub(crate) screens: Vec<Screen<A::Msg>>,
    pub(crate) hold: Option<Hold>,
    pub(crate) pointer: Option<(usize, f32, f32)>,
    timers: Vec<(f64, A::Msg)>,
    sender: Sender<A::Msg>,
    requests: Vec<Request>,
    pub(crate) dirty: bool,
    /// What changed on every screen since the last frame.
    damage: Vec<Damage>,
    wake: f64,
    quit: Option<i32>,
}

/// How fast the ring opens again when a key is let go too early, for the whole way.
const LET_GO: f64 = 500.0;

impl<A: App> Engine<A> {
    /// Starts a program.
    pub fn new(app: A, options: Options) -> Self {
        let mut engine = Self {
            app,
            env: Env::new(options.lang, options.mood, options.still),
            ui: Ui { keys: true, ..Ui::default() },
            studio: Studio::new(),
            screens: Vec::new(),
            hold: None,
            pointer: None,
            timers: Vec::new(),
            sender: Sender::new(),
            requests: Vec::new(),
            dirty: true,
            damage: Vec::new(),
            wake: f64::INFINITY,
            quit: None,
        };
        let mut cx = engine.cx();
        engine.app.start(&mut cx);
        engine.apply(cx);
        engine
    }

    /// The program.
    pub fn app(&self) -> &A {
        &self.app
    }

    /// Adds a screen of so many device pixels and returns its number.
    pub fn add_screen(&mut self, width: i32, height: i32, scale: f32) -> usize {
        self.screens.push(Screen { size: Px::default(), scale, scene: Scene::default(), regions: Vec::new() });
        self.resize(self.screens.len() - 1, width, height, scale);
        self.screens.len() - 1
    }

    /// Removes all screens, for instance because a monitor was plugged in.
    pub fn clear_screens(&mut self) {
        self.screens.clear();
        self.damage.clear();
        self.pointer = None;
    }

    /// A screen has another size now.
    pub fn resize(&mut self, screen: usize, width: i32, height: i32, scale: f32) {
        let s = &mut self.screens[screen];
        s.size = Px::new(0, 0, width.max(1), height.max(1));
        s.scale = scale;
        s.scene = Scene::default();
        self.dirty = true;
    }

    /// The exit code, once the program asked to end.
    pub fn ended(&self) -> Option<i32> {
        self.quit
    }

    /// Becomes readable when another thread sent a message; call [`frame`](Engine::frame) then.
    pub fn bell(&self) -> BorrowedFd<'_> {
        self.sender.bell()
    }

    /// What the back end is asked to do since the last call.
    pub fn requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// When [`frame`](Engine::frame) has to be called again even if nothing happens, in milliseconds
    /// on the same clock. Infinite at rest: a page that does not move costs nothing.
    pub fn wake_at(&self) -> f64 {
        let timer = self.timers.iter().map(|t| t.0).fold(f64::INFINITY, f64::min);
        if self.dirty { 0.0 } else { self.wake.min(timer) }
    }

    /// Whether something is moving, so the next frame should come with the next refresh.
    pub fn moving(&self) -> bool {
        self.wake.is_finite()
    }

    /// Changes the colours from outside, for instance because the desktop did.
    pub fn set_mood(&mut self, mood: Mood) {
        if self.env.mood != mood {
            self.env.set_mood(mood);
            self.dirty = true;
        }
    }

    /// Tells the program that its first picture is on a monitor.
    pub fn shown(&mut self) {
        let mut cx = self.cx();
        self.app.shown(&mut cx);
        self.apply(cx);
    }

    /// Something the person did, and when, on the clock of [`frame`](Engine::frame).
    pub fn input(&mut self, now: f64, event: Event) {
        // The last frame may be long ago; whatever starts with this event starts now.
        self.env.now = now.max(self.env.now);
        if self.dirty && matches!(event, Event::Key(_) | Event::Button(_)) {
            // What a key does depends on the page it meets, and the one before may have changed it.
            self.refresh();
        }
        self.dirty = true;
        match event {
            Event::Key(key) => self.on_key(&key),
            Event::Move { screen, x, y } => self.on_move(screen, x, y),
            Event::Button(down) => self.on_button(down),
            Event::Scroll(by) => self.on_scroll(by),
            Event::Leave => {
                self.pointer = None;
                self.env.hover = None;
                self.ui.hover_row = None;
            }
            Event::Caps(on) => self.env.caps = on,
            Event::Layout(name) => self.env.layout = name,
            Event::Keyboard(there) => self.env.keyboard = there,
        }
    }

    /// Brings everything up to `now` and returns for every screen what has to be drawn again.
    pub fn frame(&mut self, now: f64) -> Vec<Damage> {
        self.env.now = now.max(self.env.now);
        for msg in self.sender.take() {
            self.send(msg);
        }
        loop {
            let due = self.timers.iter().enumerate().filter(|(_, t)| t.0 <= self.env.now);
            let Some((i, _)) = due.min_by(|a, b| a.1.0.total_cmp(&b.1.0)) else { break };
            let (_, msg) = self.timers.remove(i);
            self.send(msg);
        }
        self.advance_hold();
        if self.dirty || self.env.now >= self.wake {
            self.refresh();
        }
        let mut damage = std::mem::take(&mut self.damage);
        damage.resize_with(self.screens.len(), Damage::default);
        damage
    }

    /// Lays out every screen again and collects what changed.
    fn refresh(&mut self) {
        self.dirty = false;
        self.studio.shaper.begin_frame();
        let mut damage = std::mem::take(&mut self.damage);
        damage.resize_with(self.screens.len(), Damage::default);
        // The first page of a kind may hand the focus to one of its components, or turn out to be
        // longer than the screen: then the program has to see it again.
        for _ in 0..3 {
            self.wake = f64::INFINITY;
            for (i, d) in damage.iter_mut().enumerate() {
                d.extend(&self.build(i));
            }
            self.level_scrolls();
            let read = self.note_ends();
            if !self.settle_focus() && !read {
                break;
            }
        }
        if self.hold.is_some() {
            self.wake = self.wake.min(self.env.now + FRAME);
        }
        self.damage = damage;
    }

    /// All screens show the same page, and nobody knows at which one the person looks. So a scroll area moves
    /// as far, and in steps as small, as the screen with the least room needs.
    fn level_scrolls(&mut self) {
        let mut all: Vec<(Id, f32, f32)> = Vec::new();
        for r in self.screens.iter().flat_map(|s| &s.regions) {
            let What::Scroll { most, page, .. } = r.what else { continue };
            match all.iter_mut().find(|a| a.0 == r.id) {
                Some(a) => (a.1, a.2) = (a.1.max(most), a.2.min(page)),
                None => all.push((r.id, most, page)),
            }
        }
        for r in self.screens.iter_mut().flat_map(|s| &mut s.regions) {
            if let (What::Scroll { far, page, .. }, Some(a)) = (&mut r.what, all.iter().find(|a| a.0 == r.id)) {
                (*far, *page) = (a.1, a.2);
            }
        }
    }

    /// Remembers which scroll areas show their end on every screen. True when there is a new one.
    fn note_ends(&mut self) -> bool {
        let (ui, read) = (&self.ui, &mut self.env.read);
        let mut new = false;
        for r in self.screens.iter().flat_map(|s| &s.regions) {
            if let What::Scroll { far, .. } = r.what {
                let at = ui.scrolls.get(&r.id).copied().unwrap_or(0.0);
                new |= at >= far - 1.0 && read.insert(r.id);
            }
        }
        new
    }

    fn build(&mut self, i: usize) -> Damage {
        let (size, scale) = (self.screens[i].size, self.screens[i].scale);
        let (w, h) = (size.w() as f32 / scale, size.h() as f32 / scale);
        self.env.width = w;
        self.env.height = h;
        self.env.scale = scale;
        self.env.next.set(f64::INFINITY);
        self.studio.words.clear();
        self.studio.broken.clear();
        let node = self.app.view(&self.env);
        let laid =
            Layouter { env: &self.env, studio: &mut self.studio, ui: &self.ui }.node(node, Room::exact(w, h), Id(1));
        let mut emitter = Emitter::new(&self.env, &mut self.ui, &mut self.studio);
        emitter.emit(laid, 0.0, 0.0, Rect::new(0.0, 0.0, w, h));
        let (items, regions) = (emitter.items, emitter.regions);
        if cfg!(debug_assertions) {
            each_its_own(&regions);
        }
        let scene = Scene::new(size, items);
        let damage = scene.damage_since(&self.screens[i].scene);
        self.screens[i].scene = scene;
        self.screens[i].regions = regions;
        self.wake = self.wake.min(self.env.next.get());
        damage
    }

    /// Draws a part of a screen: `put(y, x, pixels)` gets finished rows of premultiplied ARGB.
    pub fn paint(&mut self, screen: usize, area: Px, put: impl FnMut(i32, i32, &[u32])) {
        self.screens[screen].scene.paint(&mut self.studio, self.env.palette(), area, put);
    }

    /// Hands a message to the program.
    pub fn send(&mut self, msg: A::Msg) {
        let mut cx = self.cx();
        self.app.update(msg, &mut cx);
        self.apply(cx);
    }

    pub(crate) fn cx(&self) -> Cx<A::Msg> {
        Cx::new(self.sender.clone(), &self.env)
    }

    pub(crate) fn apply(&mut self, cx: Cx<A::Msg>) {
        self.dirty = true;
        for command in cx.commands {
            match command {
                Command::Quit(code) => self.quit = self.quit.or(Some(code)),
                Command::After(at, msg) => self.timers.push((at, msg)),
                Command::Focus(id) => self.env.focus = id,
                Command::Lang(lang) => self.env.lang = lang,
                Command::Tongue(tongue) => self.env.tongue = tongue,
                Command::Mood(mood) => self.env.set_mood(mood),
                Command::Still(still) => self.env.set_still(still),
                Command::Top(id) => {
                    self.ui.scrolls.remove(&id);
                    self.ui.lists.remove(&id);
                }
                Command::Back(request) => self.requests.push(request),
            }
        }
    }

    /// Makes sure the focus is on something that is on the page. True when it moved.
    fn settle_focus(&mut self) -> bool {
        let Some(screen) = self.screens.get(self.active()) else { return false };
        let there = |id: Id| screen.regions.iter().any(|r| r.id == id && r.stops());
        if self.env.focus.is_some_and(there) {
            return false;
        }
        let first = screen.regions.iter().find(|r| r.autofocus && r.stops()).map(|r| r.id);
        let moved = first != self.env.focus;
        self.env.focus = first;
        moved
    }

    /// The screen the person looks at: the one with the pointer, or the first.
    pub(crate) fn active(&self) -> usize {
        self.pointer.map_or(0, |p| p.0).min(self.screens.len().saturating_sub(1))
    }

    pub(crate) fn begin_hold(&mut self, id: Id, ms: f32, by_key: bool) {
        let from = self.env.held.filter(|h| h.0 == id).map_or(0.0, |h| h.1);
        let since = self.env.now - f64::from(from * ms);
        self.hold = Some(Hold { id, since, ms, left: None, by_key });
    }

    pub(crate) fn end_hold(&mut self) {
        let now = self.env.now;
        if let Some(h) = self.hold.as_mut().filter(|h| h.left.is_none()) {
            h.left = Some((now, ((now - h.since) as f32 / h.ms).clamp(0.0, 1.0)));
        }
    }

    fn advance_hold(&mut self) {
        let Some(hold) = self.hold else {
            self.env.held = None;
            return;
        };
        self.dirty = true;
        let part = match hold.left {
            Some((at, from)) => from - ((self.env.now - at) / LET_GO) as f32,
            None => (self.env.now - hold.since) as f32 / hold.ms.max(1.0),
        };
        if hold.left.is_some() && part <= 0.0 {
            self.hold = None;
            self.env.held = None;
            return;
        }
        self.env.held = Some((hold.id, part.clamp(0.0, 1.0)));
        if hold.left.is_none() && part >= 1.0 {
            self.hold = None;
            self.env.held = None;
            let on = self.region(hold.id).and_then(|r| match &r.what {
                What::Press { on, .. } => on.clone(),
                _ => None,
            });
            if let Some(msg) = on {
                self.send(msg);
            }
        }
    }

    pub(crate) fn region(&self, id: Id) -> Option<&Region<A::Msg>> {
        self.screens.get(self.active())?.regions.iter().find(|r| r.id == id)
    }

    /// The middle of what can be seen of a component.
    #[cfg(feature = "headless")]
    pub(crate) fn center_of(&self, id: Id) -> Option<(f32, f32)> {
        self.region(id).map(|r| (r.clip.x + r.clip.w / 2.0, r.clip.y + r.clip.h / 2.0))
    }

    pub(crate) fn tell_key(&mut self, key: &crate::input::Key) {
        if key.press == Press::Up && self.hold.is_some_and(|h| h.by_key) {
            self.end_hold();
        }
        let mut cx = self.cx();
        self.app.key(key, &mut cx);
        self.apply(cx);
    }
}

/// Two parts of a page with one id are a trap: what is meant for the second goes to the first, and a button
/// inside a scroll area of the same name cannot be pressed. This finds it while a program is made and tested.
fn each_its_own<M>(regions: &[Region<M>]) {
    for (i, r) in regions.iter().enumerate() {
        if let Some(first) = regions[..i].iter().find(|f| f.id == r.id) {
            let (a, b) = (first.what.name(), r.what.name());
            panic!("two parts of the page have the same id: {a} at {:?} and {b} at {:?}", first.rect, r.rect);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        input::{Code, Key},
        node::Node,
        prelude::*,
    };

    #[derive(Default)]
    struct Form {
        name: String,
        held: bool,
        rang: bool,
    }

    #[derive(Clone)]
    enum Msg {
        Name(String),
        Held,
        Rang,
    }

    impl App for Form {
        type Msg = Msg;

        fn view(&self, _: &Env) -> Node<Msg> {
            col![
                field("name", "Name", &*self.name, Msg::Name).autofocus(),
                action("Hold", Msg::Held).id("hold").hold(2000.0)
            ]
        }

        fn update(&mut self, msg: Msg, _: &mut Cx<Msg>) {
            match msg {
                Msg::Name(name) => self.name = name,
                Msg::Held => self.held = true,
                Msg::Rang => self.rang = true,
            }
        }

        fn key(&mut self, key: &Key, cx: &mut Cx<Msg>) {
            if key.code == Code::Escape && key.press == Press::Down {
                cx.after(1000.0, Msg::Rang);
            }
        }
    }

    fn open() -> Engine<Form> {
        let mut engine = Engine::new(Form::default(), Options::default());
        engine.add_screen(800, 600, 1.0);
        engine.frame(0.0);
        engine
    }

    #[test]
    fn keys_that_arrive_together_all_count() {
        let mut engine = open();
        for c in "şule".chars() {
            engine.input(5.0, Event::Key(Key::down(Code::Char(c))));
            engine.input(5.0, Event::Key(Key::up(Code::Char(c))));
        }
        assert!(!engine.frame(6.0)[0].is_empty());
        assert_eq!(engine.app().name, "şule");
    }

    #[test]
    fn a_hold_begins_with_the_key_even_after_a_long_rest() {
        let mut engine = open();
        engine.input(60_000.0, Event::Key(Key::down(Code::Tab)));
        engine.frame(60_000.0);
        // Nothing happens for ten minutes, and nothing is drawn.
        engine.input(660_000.0, Event::Key(Key::down(Code::Enter)));
        for ms in [1.0, 1000.0, 1999.0] {
            engine.frame(660_000.0 + ms);
            assert!(!engine.app().held, "after {ms} ms");
        }
        engine.frame(662_001.0);
        assert!(engine.app().held);
    }

    #[test]
    fn a_timer_begins_with_the_key_that_set_it() {
        let mut engine = open();
        engine.input(90_000.0, Event::Key(Key::down(Code::Escape)));
        engine.frame(90_001.0);
        assert!(!engine.app().rang);
        assert!((engine.wake_at() - 91_000.0).abs() < 1.0);
        engine.frame(91_000.0);
        assert!(engine.app().rang);
    }
}
