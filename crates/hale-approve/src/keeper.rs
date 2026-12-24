//! The part that waits.
//!
//! It runs as long as the computer does, so it holds almost nothing: the keyboards, from which the kernel
//! only passes on the four keys, and a line to the system service. When it is time it starts the screen as
//! a program of its own and watches over it. Whatever happens to the screen, the desktop comes back.

use crate::{
    chord::{Chord, keys},
    wire::{Lines, Order, SOCKET, is_show},
};
use hale_ui::kms::{
    Uevents, active_terminal, allow_switching,
    evdev::{Device, Input},
    give_back,
};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::ioctl_fionbio,
    process::{Pid, PidfdFlags, Signal, kill_process, pidfd_open},
};
use std::{
    fs,
    io::{self, Read, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::PathBuf,
    process::{Child, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

/// A line longer than this is no wish to show the screen, so it is not even kept.
const SHORT: usize = 4096;
/// Programs on the desktop can ask for the screen, which takes the keyboard away from the person. So
/// they get it this many times in a row, …
const SHOWS: f32 = 5.0;
/// … and then once in so many seconds. The four keys always work.
const SHOW_EVERY: f32 = 10.0;

/// How the keeper is set up.
pub struct Setup {
    /// The socket of the system service.
    pub socket: PathBuf,
    /// The program with the screen.
    pub screen: PathBuf,
    /// Which terminals are involved, for [`Setup::give_back`] after this program itself was killed.
    pub note: PathBuf,
    /// The screen has to say something for the first time within this time: a display driver may still
    /// be loading.
    pub first: Duration,
    /// And then at least this often. Otherwise it hangs.
    pub silence: Duration,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            socket: SOCKET.into(),
            screen: "/usr/libexec/hale/hale-approve-screen".into(),
            note: "/run/hale-approve/terminals".into(),
            first: Duration::from_secs(15),
            silence: Duration::from_secs(12),
        }
    }
}

impl Setup {
    /// Brings the desktop back after everything else has ended: reads the note and follows it.
    pub fn give_back(&self) {
        // Whatever the note says, and also when there is none: nobody may be locked in.
        unlock();
        let Ok(note) = fs::read_to_string(&self.note) else { return };
        let _ = fs::remove_file(&self.note);
        let mut numbers = note.split_whitespace().map_while(|n| n.parse::<u16>().ok());
        if let (Some(from), Some(to)) = (numbers.next(), numbers.next()) {
            back(Some(from).filter(|n| *n != 0), to);
        }
    }

    /// Writes down which terminals are involved.
    fn note(&self, from: Option<u16>, to: u16) {
        if let Err(e) = fs::write(&self.note, format!("{} {to}\n", from.unwrap_or_default())) {
            eprintln!("{}: {e}", self.note.display());
        }
    }
}

/// The screen forbids everybody to switch terminals while it is open, and the kernel keeps to that even when
/// the screen is killed. So this comes first whenever a screen has ended, however it did.
fn unlock() {
    match allow_switching() {
        Err(e) if e.kind() != io::ErrorKind::NotFound => eprintln!("terminals may stay locked: {e}"),
        _ => {}
    }
}

/// Goes back to terminal `to`. When the screen crashed before it named its own terminal, that is whatever is
/// in front now and was not before.
fn back(from: Option<u16>, to: u16) {
    let from = from.or_else(active_terminal).unwrap_or_default();
    if from != to && from != 0 && to != 0 && !give_back(from, to) {
        eprintln!("terminal {to} does not come back to the front");
    }
}

/// The running screen.
struct Screen {
    child: Child,
    says: ChildStdout,
    lines: Lines,
    end: Option<OwnedFd>,
    /// When it has to have said something.
    deadline: Instant,
    /// The terminal that was in front before.
    before: u16,
    /// The terminal of the screen.
    own: Option<u16>,
    /// It is closing; whoever asks from now on needs a new one.
    leaving: bool,
}

/// The line to the system service.
struct Haled {
    stream: UnixStream,
    lines: Lines,
}

struct Keyboard {
    name: usize,
    device: Device,
}

/// Waits for ever.
pub struct Keeper {
    setup: Setup,
    keyboards: Vec<Keyboard>,
    names: usize,
    chord: Chord,
    /// The terminal that was in front when some of the four keys were held and one was still missing. Others
    /// hear them as well: unless it is told not to, logind has the login screen shown at the last one.
    place: Option<u16>,
    uevents: Uevents,
    haled: Option<Haled>,
    /// When to look for the system service again, and how long to wait after that.
    retry: (Instant, Duration),
    screen: Option<Screen>,
    /// Somebody asked for the screen while it was closing.
    again: bool,
    /// How often the screen may still be asked for, and since when.
    shows: (f32, Instant),
}

impl Keeper {
    /// Opens the keyboards.
    pub fn new(setup: Setup) -> io::Result<Self> {
        // Listen first: a keyboard that appears while the others are opened is not missed.
        let uevents = Uevents::listen()?;
        let mut keeper = Self {
            setup,
            keyboards: Vec::new(),
            names: 0,
            chord: Chord::default(),
            place: None,
            uevents,
            haled: None,
            retry: (Instant::now(), Duration::from_secs(1)),
            screen: None,
            again: false,
            shows: (SHOWS, Instant::now()),
        };
        keeper.look();
        Ok(keeper)
    }

    /// Opens every real keyboard that is not open yet.
    fn look(&mut self) {
        Device::paths().into_iter().for_each(|p| self.plugged(p));
    }

    fn plugged(&mut self, path: PathBuf) {
        if self.keyboards.iter().any(|k| k.device.path() == path) {
            return;
        }
        let Ok(device) = Device::open(&path) else { return };
        if !device.is_keyboard() {
            return;
        }
        if let Some(why) = device.doubt() {
            return eprintln!("{} does not count: {why}", path.display());
        }
        if let Err(e) = device.only(&keys()) {
            eprintln!("{} sends every key, not only the four: {e}", path.display());
        }
        self.names += 1;
        self.chord.now_held(self.names, &device.down());
        self.keyboards.push(Keyboard { name: self.names, device });
    }

    fn unplugged(&mut self, i: usize) {
        self.chord.forget(self.keyboards.remove(i).name);
    }

    /// Serves until something goes wrong that a new start may heal.
    pub fn run(mut self) -> io::Result<()> {
        loop {
            self.connect();
            self.wait()?;
            self.watch();
        }
    }

    fn connect(&mut self) {
        if self.haled.is_some() || Instant::now() < self.retry.0 {
            return;
        }
        let stream = UnixStream::connect(&self.setup.socket).and_then(|mut s| {
            s.write_all(&Order::Subscribe.line())?;
            s.set_nonblocking(true)?;
            Ok(s)
        });
        match stream {
            Ok(stream) => {
                self.haled = Some(Haled { stream, lines: Lines::new(SHORT) });
                self.retry.1 = Duration::from_secs(1);
            }
            Err(_) => self.later(),
        }
    }

    /// Tries again after a while, longer every time.
    fn later(&mut self) {
        self.haled = None;
        self.retry = (Instant::now() + self.retry.1, (self.retry.1 * 2).min(Duration::from_secs(60)));
    }

    /// When something has to be done even if nobody moves.
    fn limit(&self) -> Option<Duration> {
        let until = |t: Instant| t.saturating_duration_since(Instant::now());
        let screen = self.screen.as_ref().map(|s| until(s.deadline));
        let retry = self.haled.is_none().then(|| until(self.retry.0));
        screen.into_iter().chain(retry).min()
    }

    fn wait(&mut self) -> io::Result<()> {
        let limit = self.limit().map(|d| Timespec { tv_sec: d.as_secs() as i64, tv_nsec: i64::from(d.subsec_nanos()) });
        let (haled, says, ended, keys) = {
            let mut fds = vec![PollFd::new(&self.uevents, PollFlags::IN)];
            fds.extend(self.haled.iter().map(|h| PollFd::new(&h.stream, PollFlags::IN)));
            let says = fds.len();
            // While it is closing there is nothing more to hear.
            fds.extend(self.screen.iter().filter(|s| !s.leaving).map(|s| PollFd::new(&s.says, PollFlags::IN)));
            let end = fds.len();
            fds.extend(self.screen.iter().filter_map(|s| s.end.as_ref()).map(|e| PollFd::new(e, PollFlags::IN)));
            let keys = fds.len();
            fds.extend(self.keyboards.iter().map(|k| PollFd::new(&k.device, PollFlags::IN)));
            match poll(&mut fds, limit.as_ref()) {
                Ok(_) | Err(rustix::io::Errno::INTR) => {}
                Err(e) => return Err(e.into()),
            }
            let ready = |r: std::ops::Range<usize>| fds[r].iter().any(|f| !f.revents().is_empty());
            let all = (ready(1..says), ready(says..end), ready(end..keys), ready(keys..fds.len()));
            if ready(0..1) {
                drop(fds);
                self.plugging();
            }
            all
        };
        if keys {
            self.pressed();
        }
        if haled {
            self.told();
        }
        if says {
            self.screen_says();
        }
        if ended {
            self.closed();
        }
        Ok(())
    }

    /// Keyboards came or went.
    fn plugging(&mut self) {
        for event in self.uevents.read() {
            match (event.subsystem.as_str(), event.action.as_str(), event.node) {
                ("input", "add", Some(path)) => self.plugged(path),
                ("input", "remove", Some(path)) => {
                    if let Some(i) = self.keyboards.iter().position(|k| k.device.path() == path) {
                        self.unplugged(i);
                    }
                }
                ("input", "change", None) => self.look(),
                _ => {}
            }
        }
    }

    fn pressed(&mut self) {
        let mut complete = false;
        let (mut gone, mut used) = (Vec::new(), Vec::new());
        for (i, k) in self.keyboards.iter().enumerate() {
            let chord = &mut self.chord;
            let read = k.device.read(|input| match input {
                Input::Key(code, value) => {
                    used.push(k.name);
                    complete |= chord.key(k.name, code, value);
                }
                Input::Dropped => chord.now_held(k.name, &k.device.down()),
                Input::Lamp => {}
            });
            if read.is_err() {
                gone.push(i);
            }
        }
        gone.into_iter().rev().for_each(|i| self.unplugged(i));
        if complete && self.honest(&used) {
            let place = self.place.take();
            self.show(place);
        } else {
            self.place = self.chord.is_begun().then(active_terminal).flatten();
        }
    }

    /// Looks once more at the keyboards that the four came from: those that were `used` just now, and those on
    /// which one is held. Who may write to them can have changed since they were opened, and then they do not
    /// count any more.
    fn honest(&mut self, used: &[usize]) -> bool {
        let mut all = true;
        for i in (0..self.keyboards.len()).rev() {
            let k = &self.keyboards[i];
            let part = used.contains(&k.name) || self.chord.uses(k.name);
            if let Some(why) = part.then(|| k.device.doubt()).flatten() {
                eprintln!("{} does not count any more: {why}", k.device.path().display());
                self.unplugged(i);
                all = false;
            }
        }
        all || self.chord.is_held()
    }

    fn told(&mut self) {
        let Some(haled) = &mut self.haled else { return };
        let mut buffer = [0; 4096];
        let mut show = false;
        let alive = loop {
            match haled.stream.read(&mut buffer) {
                Ok(0) => break false,
                Ok(n) => haled.lines.feed(&buffer[..n], |line| show |= line.is_some_and(is_show)),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break true,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break false,
            }
        };
        if !alive {
            self.later();
        }
        if show && self.may_show() {
            self.show(None);
        }
    }

    fn may_show(&mut self) -> bool {
        let left = (self.shows.0 + self.shows.1.elapsed().as_secs_f32() / SHOW_EVERY).min(SHOWS);
        let may = left >= 1.0;
        self.shows = (if may { left - 1.0 } else { left }, Instant::now());
        if !may {
            eprintln!("the approval screen was asked for too often");
        }
        may
    }

    /// Opens the screen, unless it is open. At the end the person is back at the terminal `place`, or at the
    /// one in front now.
    fn show(&mut self, place: Option<u16>) {
        if let Some(screen) = &self.screen {
            self.again |= screen.leaving;
            return;
        }
        let before = place.or_else(active_terminal).unwrap_or_default();
        self.setup.note(None, before);
        let child = Command::new(&self.setup.screen)
            .arg("--socket")
            .arg(&self.setup.socket)
            .args((before != 0).then(|| ["--back".to_owned(), before.to_string()]).into_iter().flatten())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => return eprintln!("{} does not start: {e}", self.setup.screen.display()),
        };
        let says = child.stdout.take().expect("the output was asked for");
        let _ = ioctl_fionbio(&says, true);
        let end = Pid::from_child(&child);
        let end = pidfd_open(end, PidfdFlags::empty()).inspect_err(|e| eprintln!("pidfd: {e}")).ok();
        let (lines, deadline) = (Lines::new(256), Instant::now() + self.setup.first);
        self.screen = Some(Screen { child, says, lines, end, deadline, before, own: None, leaving: false });
    }

    fn screen_says(&mut self) {
        let Some(screen) = &mut self.screen else { return };
        let mut buffer = [0; 256];
        let mut own = None;
        loop {
            match screen.says.read(&mut buffer) {
                Ok(n) if n > 0 => screen.lines.feed(&buffer[..n], |line| match line {
                    Some(b"leaving") => screen.leaving = true,
                    Some(line) => {
                        own = own.or_else(|| std::str::from_utf8(line).ok()?.strip_prefix("terminal ")?.parse().ok())
                    }
                    None => {}
                }),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                // It closed its end: it is on its way out, orderly or not.
                _ => {
                    screen.leaving = true;
                    break;
                }
            }
        }
        screen.deadline = Instant::now() + self.setup.silence;
        if let Some(own) = own.filter(|n| *n != 0) {
            screen.own = Some(own);
            self.setup.note(screen.own, screen.before);
        }
    }

    /// Looks whether the screen has ended, or has to be ended.
    fn watch(&mut self) {
        let Some(screen) = &mut self.screen else { return };
        if screen.end.is_none() && !matches!(screen.child.try_wait(), Ok(None)) {
            return self.closed();
        }
        if Instant::now() >= screen.deadline {
            eprintln!("the approval screen hangs and is ended");
            let _ = kill_process(Pid::from_child(&screen.child), Signal::KILL);
            // It cannot refuse, but the kernel may take a moment; do not ask again at once.
            (screen.deadline, screen.leaving) = (Instant::now() + self.setup.silence, true);
        }
    }

    /// The screen has ended.
    fn closed(&mut self) {
        let Some(mut screen) = self.screen.take() else { return };
        match screen.child.wait() {
            Ok(status) if status.success() => {}
            Ok(status) => eprintln!("the approval screen ended with {status}"),
            Err(e) => eprintln!("the approval screen cannot be waited for: {e}"),
        }
        unlock();
        back(screen.own, screen.before);
        let _ = fs::remove_file(&self.setup.note);
        // The keys went to the screen alone while it was open.
        for k in &self.keyboards {
            let _ = k.device.read(|_| ());
            self.chord.now_held(k.name, &k.device.down());
        }
        if std::mem::take(&mut self.again) {
            self.show(None);
        }
    }
}
