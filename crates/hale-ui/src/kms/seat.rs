//! Everything a person sits in front of, and the loop that serves it.

use super::{
    LEFT, STOPPED, Setup, Terminal, card,
    card::Card,
    evdev,
    keys::{Keyboards, Wish},
    output::Output,
    pointer::Pointer,
    sys,
    uevent::Uevents,
    vt::Vt,
};
use crate::{
    app::{App, Request},
    engine::{Engine, Options},
    input::{Event, Press},
};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    io,
    os::fd::AsFd,
    path::PathBuf,
    time::{Duration, Instant},
};

/// The monitors and the terminal. Dropping it gives them back without a flash of text in between.
pub(super) struct Display {
    outputs: Vec<Output>,
    /// The card each output hangs on.
    on: Vec<usize>,
    cards: Vec<Card>,
    vt: Option<Vt>,
    // Last, because the kernel asks by signal whether the terminal may be switched.
    signals: sys::Signals,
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
    fn light(&mut self, keep: bool, forced: Option<f32>) -> io::Result<()> {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    /// In front and drawing.
    Here,
    /// Somebody else has the display.
    Away,
    /// The monitors are off to save power.
    Dark,
}

pub(super) struct Seat<A: App> {
    engine: Engine<A>,
    keyboards: Keyboards,
    #[cfg(feature = "pointer")]
    mice: Option<super::mice::Mice>,
    pointer: Pointer,
    display: Display,
    uevents: Option<Uevents>,
    setup: Setup,
    state: State,
    /// Devices that were not ready when they appeared, and when to try them again.
    later: Vec<(Instant, u8, PathBuf)>,
    /// When to look at the monitors again after something about them changed.
    recheck: Option<Instant>,
    touched: Instant,
    start: Instant,
}

impl<A: App> Seat<A> {
    pub fn open(app: A, options: Options, setup: Setup) -> io::Result<Self> {
        let signals = sys::Signals::catch()?;
        let uevents = Uevents::listen().ok();
        let mut keyboards = Keyboards::new(&setup.layout, &setup.variant)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the keyboard layouts of xkb are missing"))?;
        (keyboards.grab, keyboards.physical_only) = (setup.grab, setup.physical_only);
        let vt = match setup.terminal {
            Terminal::New => Some(Vt::take(None)?),
            Terminal::Number(n) => Some(Vt::take(Some(n))?),
            Terminal::None => None,
        };
        let mut display = Display { outputs: Vec::new(), on: Vec::new(), cards: Vec::new(), vt, signals };
        let start = Instant::now();
        while let Err(e) = display.light(setup.keep_mode, setup.scale) {
            if display.signals.take() & sys::END != 0 {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if setup.patience.is_some_and(|p| start.elapsed() > p) {
                return Err(e);
            }
            wait(&mut [PollFd::new(display.signals.bell(), PollFlags::IN)], Duration::from_millis(150));
        }
        let mut seat = Self {
            engine: Engine::new(app, options),
            keyboards,
            #[cfg(feature = "pointer")]
            mice: setup.pointer.then(super::mice::Mice::new),
            pointer: Pointer::new(setup.pointer),
            display,
            uevents,
            setup,
            state: State::Here,
            later: Vec::new(),
            recheck: None,
            touched: Instant::now(),
            start: Instant::now(),
        };
        seat.screens();
        seat.devices();
        Ok(seat)
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    /// Tells the program about the monitors there are.
    fn screens(&mut self) {
        self.engine.clear_screens();
        for o in &self.display.outputs {
            self.engine.add_screen(o.size.w(), o.size.h(), o.scale);
        }
        self.pointer.renew(&self.display.outputs);
    }

    /// Opens every keyboard and mouse.
    fn devices(&mut self) {
        for path in evdev::Device::paths() {
            self.add(path, 0);
        }
        let mut out = vec![self.keyboards.layout()];
        out.push(Event::Keyboard(!self.keyboards.is_empty()));
        self.tell(out);
    }

    fn add(&mut self, path: PathBuf, tries: u8) {
        let mut out = Vec::new();
        self.keyboards.add(&path, &mut out);
        #[cfg(feature = "pointer")]
        if self.mice.as_mut().is_some_and(|m| !m.add(&path)) && tries < 8 {
            self.later.push((Instant::now() + Duration::from_millis(250), tries + 1, path));
        }
        #[cfg(not(feature = "pointer"))]
        let _ = tries;
        self.tell(out);
    }

    fn tell(&mut self, events: Vec<Event>) {
        let now = self.now();
        for event in events {
            if matches!(&event, Event::Key(k) if k.press == Press::Down && k.text.is_some()) {
                self.pointer.hide(&mut self.display.outputs);
            }
            self.engine.input(now, event);
        }
    }

    /// Serves the program until it ends.
    pub fn run(mut self) -> io::Result<(i32, Display)> {
        let code = loop {
            if let Some(code) = self.turn()? {
                break code;
            }
        };
        self.keyboards.close_all(&mut Vec::new());
        Ok((code, self.display))
    }

    fn turn(&mut self) -> io::Result<Option<i32>> {
        if !self.display.outputs.iter().any(Output::is_waiting) {
            let damage = self.engine.frame(self.now());
            for request in self.engine.requests() {
                self.request(request);
            }
            if let Some(code) = self.engine.ended() {
                return Ok(Some(code));
            }
            for (o, d) in self.display.outputs.iter_mut().zip(&damage) {
                o.stale(d);
            }
            if self.state == State::Here {
                self.draw()?;
            }
        }
        self.wait();
        self.signals()
    }

    fn request(&mut self, request: Request) {
        match request {
            Request::Keyboard { layout, variant } => {
                let mut out = Vec::new();
                if !self.keyboards.set_layout(&layout, &variant, &mut out) {
                    eprintln!("keyboard: xkb does not know the layout {layout:?} {variant:?}");
                }
                self.tell(out);
            }
            Request::Pointer(show) => {
                self.pointer.wanted = show && self.setup.pointer;
                if !show {
                    self.pointer.hide(&mut self.display.outputs);
                    self.tell(vec![Event::Leave]);
                }
            }
        }
    }

    fn draw(&mut self) -> io::Result<()> {
        for (i, o) in self.display.outputs.iter_mut().enumerate() {
            let card = &self.display.cards[self.display.on[i]];
            if let Err(e) = o.draw(card, &mut self.engine, i, self.pointer.sprite(i)) {
                // The monitor or the whole card is gone, or the display was taken from us.
                eprintln!("display: {}: {e}", o.plan.name);
                self.recheck = Some(Instant::now() + Duration::from_millis(300));
                self.state = State::Away;
                break;
            }
        }
        Ok(())
    }

    /// Sleeps until something happens and takes it in.
    fn wait(&mut self) {
        let now = Instant::now();
        let waiting = self.display.outputs.iter().any(Output::is_waiting);
        let mut limit = Duration::from_secs(3600);
        if waiting {
            limit = limit.min(Duration::from_millis(100));
        } else if self.engine.wake_at().is_finite() {
            limit = limit.min(Duration::from_secs_f64((self.engine.wake_at() - self.now()).max(0.0) / 1000.0));
        }
        for at in self.later.iter().map(|l| l.0).chain(self.recheck).chain(self.sleep_at()) {
            limit = limit.min(at.saturating_duration_since(now));
        }

        let mut fds = vec![
            PollFd::from_borrowed_fd(self.engine.bell(), PollFlags::IN),
            PollFd::new(self.display.signals.bell(), PollFlags::IN),
        ];
        fds.extend(self.uevents.iter().map(|u| PollFd::from_borrowed_fd(u.as_fd(), PollFlags::IN)));
        let cards = fds.len();
        fds.extend(self.display.cards.iter().map(|c| PollFd::from_borrowed_fd(c.as_fd(), PollFlags::IN)));
        let keys = fds.len();
        fds.extend(self.keyboards.devices().map(|d| PollFd::from_borrowed_fd(d.as_fd(), PollFlags::IN)));
        #[cfg(feature = "pointer")]
        fds.extend(self.mice.iter().map(|m| PollFd::from_borrowed_fd(m.as_fd(), PollFlags::IN)));
        wait(&mut fds, limit);
        let ready: Vec<bool> = fds.iter().map(|f| !f.revents().is_empty()).collect();
        drop(fds);

        if ready[2..cards].contains(&true) {
            self.plugged();
        }
        for (i, card) in self.display.cards.iter().enumerate().filter(|c| ready[cards + c.0]) {
            use drm::control::{Device as _, Event::PageFlip};
            for event in card.receive_events().into_iter().flatten() {
                if let PageFlip(flip) = event {
                    let ours = self.display.outputs.iter_mut().zip(&self.display.on);
                    ours.filter(|(o, on)| **on == i && o.plan.crtc == flip.crtc).for_each(|(o, _)| o.flipped());
                }
            }
        }
        if ready[keys..].contains(&true) {
            self.touched();
        }
        self.timers();
    }

    fn sleep_at(&self) -> Option<Instant> {
        self.setup.sleep_after.filter(|_| self.state == State::Here).map(|d| self.touched + d)
    }

    fn timers(&mut self) {
        let now = Instant::now();
        let due: Vec<_> = self.later.extract_if(.., |l| l.0 <= now).collect();
        for (_, tries, path) in due {
            self.add(path, tries);
        }
        if self.recheck.is_some_and(|t| t <= now) {
            self.recheck = None;
            self.relight();
        }
        if self.sleep_at().is_some_and(|t| t <= now) {
            self.state = State::Dark;
            self.power(false);
            self.engine.clear_screens();
        }
    }

    fn power(&self, on: bool) {
        for (o, card) in self.display.outputs.iter().zip(&self.display.on) {
            self.display.cards[*card].power(&o.plan, on);
        }
    }

    /// Reads keyboards and mice.
    fn touched(&mut self) {
        let (mut events, mut wishes) = (Vec::new(), Vec::new());
        let had = self.keyboards.is_empty();
        self.keyboards.read(&mut events, &mut wishes);
        if self.keyboards.is_empty() != had {
            events.push(Event::Keyboard(!self.keyboards.is_empty()));
        }
        #[cfg(feature = "pointer")]
        if let Some(mice) = &mut self.mice {
            let mut motions = Vec::new();
            mice.read(&mut motions);
            for m in motions {
                let palette = self.engine.env.palette();
                self.pointer.moved(m, &mut self.display.outputs, palette, &mut events);
            }
        }
        self.touched = Instant::now();
        if self.state == State::Dark {
            self.state = State::Here;
            self.power(true);
            self.show();
            // The key that woke the monitors is not meant for the page. Letting go is always told.
            events.retain(|e| !matches!(e, Event::Key(k) if k.press != Press::Up) && !matches!(e, Event::Button(true)));
        }
        self.tell(events);
        if let (Some(Wish::Terminal(n)), true, Some(vt)) = (wishes.first(), self.setup.switch_keys, &self.display.vt) {
            vt.go_to(*n);
        }
    }

    /// Devices came or went.
    fn plugged(&mut self) {
        let Some(all) = self.uevents.as_ref().map(Uevents::read) else { return };
        for event in all {
            match (event.subsystem.as_str(), event.action.as_str(), event.node) {
                ("input", "add", Some(path)) if self.state != State::Away => self.add(path, 0),
                ("input", "remove", Some(path)) => {
                    let mut out = Vec::new();
                    self.keyboards.remove(&path, &mut out);
                    #[cfg(feature = "pointer")]
                    if let Some(m) = &mut self.mice {
                        m.remove(&path);
                    }
                    self.tell(out);
                }
                ("input", "change", None) if self.state != State::Away => self.devices(),
                // A new monitor needs a moment, and the messages come in groups.
                ("drm", ..) => self.recheck = Some(Instant::now() + Duration::from_millis(400)),
                _ => continue,
            }
            self.tell(vec![Event::Keyboard(!self.keyboards.is_empty())]);
        }
    }

    /// Looks at the monitors again and only touches them when something is different.
    fn relight(&mut self) {
        if self.state == State::Away
            && self.display.vt.as_ref().is_some_and(|v| super::active_terminal() != Some(v.number()))
        {
            return;
        }
        if self.state != State::Away {
            let now: Vec<_> = Card::all();
            let same = now.len() == self.display.cards.len()
                && now.iter().zip(&self.display.cards).enumerate().all(|(i, (new, old))| {
                    let have =
                        self.display.outputs.iter().zip(&self.display.on).filter(|o| *o.1 == i).map(|o| &o.0.plan);
                    new.path() == old.path() && old.plans(self.setup.keep_mode).is_ok_and(|p| p.iter().eq(have))
                });
            if same {
                return;
            }
        }
        match self.display.light(self.setup.keep_mode, self.setup.scale) {
            Ok(()) => self.state = State::Here,
            Err(e) => {
                eprintln!("display: {e}");
                self.recheck = Some(Instant::now() + Duration::from_secs(2));
            }
        }
        self.screens();
    }

    /// Puts the picture back after somebody else, or nobody, used the monitors.
    fn show(&mut self) {
        for (i, o) in self.display.outputs.iter_mut().enumerate() {
            if let Err(e) = o.show(&self.display.cards[self.display.on[i]]) {
                eprintln!("display: {}: {e}", o.plan.name);
                self.recheck = Some(Instant::now() + Duration::from_millis(500));
            }
        }
        self.screens();
    }

    /// The terminal and the service manager speak in signals.
    fn signals(&mut self) -> io::Result<Option<i32>> {
        let got = self.display.signals.take();
        if got & sys::END != 0 {
            return Ok(Some(STOPPED));
        }
        if got & sys::RELEASE != 0 {
            let mut out = Vec::new();
            self.keyboards.close_all(&mut out);
            #[cfg(feature = "pointer")]
            if let Some(m) = &mut self.mice {
                m.close_all();
            }
            out.push(Event::Leave);
            self.tell(out);
            self.display.cards.iter().for_each(Card::leave);
            self.state = State::Away;
            self.engine.clear_screens();
            if let Some(vt) = &self.display.vt {
                vt.allow_leave();
            }
            if self.setup.end_when_left {
                return Ok(Some(LEFT));
            }
        }
        if got & sys::ACQUIRE != 0 {
            if let Some(vt) = &self.display.vt {
                vt.confirm_return();
            }
            if self.state == State::Away {
                self.state = State::Here;
                self.touched = Instant::now();
                for card in &self.display.cards {
                    // Monitors may have been changed while we were away.
                    if card.take().is_err() {
                        self.recheck = Some(Instant::now() + Duration::from_millis(100));
                    }
                }
                self.show();
                self.recheck.get_or_insert(Instant::now() + Duration::from_millis(400));
                self.devices();
            }
        }
        Ok(None)
    }
}

fn wait(fds: &mut [PollFd<'_>], limit: Duration) {
    let limit = Timespec { tv_sec: limit.as_secs() as i64, tv_nsec: i64::from(limit.subsec_nanos()) };
    let _ = poll(fds, Some(&limit));
}
