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
    scene: Scene,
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
    dirty: bool,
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
            self.env.mood = mood;
            self.dirty = true;
        }
    }

    /// Something the person did.
    pub fn input(&mut self, event: Event) {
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
        if !self.dirty && self.env.now < self.wake {
            return self.screens.iter().map(|_| Damage::default()).collect();
        }
        self.dirty = false;
        self.studio.shaper.begin_frame();
        let mut damage: Vec<Damage> = self.screens.iter().map(|_| Damage::default()).collect();
        // The first page of a kind may hand the focus to one of its components: then draw it again.
        for _ in 0..3 {
            self.wake = f64::INFINITY;
            for (i, d) in damage.iter_mut().enumerate() {
                d.extend(&self.build(i));
            }
            if !self.settle_focus() {
                break;
            }
        }
        if self.hold.is_some() {
            self.wake = self.wake.min(self.env.now + FRAME);
        }
        damage
    }

    fn build(&mut self, i: usize) -> Damage {
        let (size, scale) = (self.screens[i].size, self.screens[i].scale);
        let (w, h) = (size.w() as f32 / scale, size.h() as f32 / scale);
        self.env.width = w;
        self.env.height = h;
        self.env.scale = scale;
        self.env.next.set(f64::INFINITY);
        self.studio.words.clear();
        let node = self.app.view(&self.env);
        let laid =
            Layouter { env: &self.env, studio: &mut self.studio, ui: &self.ui }.node(node, Room::exact(w, h), Id(1));
        let mut emitter = Emitter::new(&self.env, &mut self.ui, &mut self.studio);
        emitter.emit(laid, 0.0, 0.0, Rect::new(0.0, 0.0, w, h));
        let (items, regions) = (emitter.items, emitter.regions);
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
        Cx::new(self.sender.clone(), self.env.now, self.env.lang)
    }

    pub(crate) fn apply(&mut self, cx: Cx<A::Msg>) {
        self.dirty = true;
        for command in cx.commands {
            match command {
                Command::Quit(code) => self.quit = self.quit.or(Some(code)),
                Command::After(at, msg) => self.timers.push((at, msg)),
                Command::Focus(id) => self.env.focus = id,
                Command::Lang(lang) => self.env.lang = lang,
                Command::Mood(mood) => self.env.mood = mood,
                Command::Still(still) => self.env.still = still,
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
