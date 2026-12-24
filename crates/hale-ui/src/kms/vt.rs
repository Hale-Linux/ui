//! Virtual terminals: taking one, and always giving the old one back.

use super::sys;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{Mode, OFlags, open},
    io,
    ioctl::Opcode,
};
use std::{
    os::fd::OwnedFd,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const VT_OPENQRY: Opcode = 0x5600;
const VT_GETMODE: Opcode = 0x5601;
const VT_SETMODE: Opcode = 0x5602;
const VT_GETSTATE: Opcode = 0x5603;
const VT_RELDISP: Opcode = 0x5605;
const VT_ACTIVATE: Opcode = 0x5606;
const VT_DISALLOCATE: Opcode = 0x5608;
const VT_LOCKSWITCH: Opcode = 0x560B;
const VT_UNLOCKSWITCH: Opcode = 0x560C;
const KDSETMODE: Opcode = 0x4B3A;
const KDGETMODE: Opcode = 0x4B3B;
const KDGKBMODE: Opcode = 0x4B44;
const KDSKBMODE: Opcode = 0x4B45;
const KD_TEXT: usize = 0;
const KD_GRAPHICS: usize = 1;
const K_UNICODE: usize = 3;
const K_OFF: usize = 4;
const VT_ACKACQ: usize = 2;

#[repr(C)]
#[derive(Default, PartialEq)]
struct VtMode {
    mode: u8,
    waitv: u8,
    relsig: i16,
    acqsig: i16,
    frsig: i16,
}

/// The kernel asks us before it switches away.
const OURS: VtMode = VtMode { mode: 1, waitv: 0, relsig: libc::SIGUSR1 as i16, acqsig: libc::SIGUSR2 as i16, frsig: 0 };

#[repr(C)]
#[derive(Default)]
struct VtStat {
    active: u16,
    signal: u16,
    state: u16,
}

fn tty(number: u16) -> io::Result<OwnedFd> {
    let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC | OFlags::NONBLOCK;
    open(format!("/dev/tty{number}"), flags, Mode::empty())
}

/// The number of the terminal in front, if this system has terminals at all.
pub fn active() -> Option<u16> {
    let mut stat = VtStat::default();
    // SAFETY: VT_GETSTATE fills a `vt_stat`, which `VtStat` mirrors.
    unsafe { sys::value(tty(0).ok()?, VT_GETSTATE, &mut stat) }.ok()?;
    Some(stat.active)
}

fn wait_for(number: u16, limit: Duration, mut meanwhile: impl FnMut()) -> bool {
    let end = Instant::now() + limit;
    loop {
        if active() == Some(number) {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        meanwhile();
        let nap = Timespec { tv_sec: 0, tv_nsec: 5_000_000 };
        let _ = poll(&mut [] as &mut [PollFd<'_>], Some(&nap));
    }
}

fn set_mode(tty: &OwnedFd, mut mode: VtMode) -> io::Result<i32> {
    // SAFETY: VT_SETMODE reads a `vt_mode`, which `VtMode` mirrors.
    unsafe { sys::value(tty, VT_SETMODE, &mut mode) }
}

fn set(tty: &OwnedFd, op: Opcode, value: usize) -> io::Result<i32> {
    // SAFETY: only used with the terminal calls above that take a number.
    unsafe { sys::number(tty, op, value) }
}

/// Puts our terminal back to text while the monitors are still ours. The kernel shows its console by force when that
/// changes, whoever has the monitors, so the picture has to be shown once more afterwards. logind does the same when
/// a session ends, too late for that; after us it finds nothing left to change.
#[cfg(feature = "seat")]
pub(super) fn text_behind() {
    let tty = open("/dev/tty", OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC, Mode::empty());
    if let Err(e) = tty.and_then(|tty| set(&tty, KDSETMODE, KD_TEXT)) {
        eprintln!("display: the last picture may not stay: {e}");
    }
}

/// Lets terminals be switched again. The kernel keeps the lock of [`Setup::stay_in_front`] when the program
/// that took it is killed, and nobody could leave its terminal any more: whoever watches over such a program
/// calls this after its end, whatever became of it. Harmless when there is no lock.
///
/// [`Setup::stay_in_front`]: super::Setup::stay_in_front
pub fn allow_switching() -> std::io::Result<()> {
    Ok(tty(0).and_then(|t| set(&t, VT_UNLOCKSWITCH, 0)).map(drop)?)
}

/// Brings the terminal `to` to the front, for a supervisor whose screen died on terminal `from`. Does
/// nothing when something else is in front already. True when `to` or something else than `from` is shown.
pub fn give_back(from: u16, to: u16) -> bool {
    let _ = allow_switching();
    if active() != Some(from) {
        return true;
    }
    let Ok(old) = tty(from) else { return false };
    // Whoever owned the terminal is gone, so nobody would answer; text mode lets the kernel switch alone.
    let _ = set_mode(&old, VtMode::default());
    let _ = set(&old, KDSETMODE, KD_TEXT);
    let _ = set(&old, KDSKBMODE, K_UNICODE);
    for _ in 0..3 {
        let _ = tty(0).and_then(|t| set(&t, VT_ACTIVATE, to.into()));
        if wait_for(to, Duration::from_secs(1), || ()) {
            drop(old);
            let _ = tty(0).and_then(|t| set(&t, VT_DISALLOCATE, from.into()));
            return true;
        }
    }
    false
}

/// As long as this lives, nobody can switch to another terminal: not by a key, not through logind.
struct Lock(OwnedFd);

impl Lock {
    fn new() -> io::Result<Self> {
        let any = tty(0)?;
        set(&any, VT_LOCKSWITCH, 0)?;
        Ok(Self(any))
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = set(&self.0, VT_UNLOCKSWITCH, 0);
    }
}

/// Frees a terminal that was only opened for us, once nothing has it open any more.
struct Free(Option<u16>);

impl Drop for Free {
    fn drop(&mut self) {
        if let Some(number) = self.0.filter(|n| active() != Some(*n)) {
            let _ = tty(0).and_then(|t| set(&t, VT_DISALLOCATE, number.into()));
        }
    }
}

/// A terminal that belongs to us.
pub(super) struct Vt {
    any: OwnedFd,
    tty: OwnedFd,
    number: u16,
    before: Option<u16>,
    keyboard: i32,
    lock: Option<Lock>,
    // Dropped after `tty`, for its effect.
    _free: Free,
}

impl Vt {
    /// Takes terminal `number`, or a free one, and brings it to the front. With `stay` nobody can take it
    /// from there before the value is dropped. Then `back` comes to the front, or what is there now.
    pub fn take(number: Option<u16>, stay: bool, back: Option<u16>) -> io::Result<Self> {
        let any = tty(0)?;
        let fresh = number.is_none();
        let number = match number {
            Some(n) => n,
            None => {
                let mut free = 0i32;
                // SAFETY: VT_OPENQRY writes one int.
                unsafe { sys::value(&any, VT_OPENQRY, &mut free) }?;
                u16::try_from(free).ok().filter(|n| (1..=63).contains(n)).ok_or(io::Errno::NODEV)?
            }
        };
        let before = back.or_else(active).filter(|a| *a != number);
        let tty = tty(number)?;
        let mut old = (0i32, K_UNICODE as i32);
        // SAFETY: both calls write one int.
        unsafe {
            sys::value(&tty, KDGETMODE, &mut old.0)?;
            let _ = sys::value(&tty, KDGKBMODE, &mut old.1);
        }
        // A keyboard that is off or raw was left behind by a program that crashed.
        let keyboard = if old.1 == K_OFF as i32 || old.1 == 0 { K_UNICODE as i32 } else { old.1 };
        let mut vt = Self { any, tty, number, before, keyboard, lock: None, _free: Free(fresh.then_some(number)) };
        vt.come(stay)?;
        Ok(vt)
    }

    fn come(&mut self, stay: bool) -> io::Result<()> {
        let end = Instant::now() + Duration::from_secs(4);
        // Another program can ask for its terminal at the same moment, and the last wish wins. So whoever has
        // to stay in front asks again, but not often: every wish is a signal to the one who has to agree.
        let patience = Duration::from_millis(if stay { 500 } else { 4000 });
        loop {
            // First, because only what is ours is put back later.
            set_mode(&self.tty, OURS)?;
            let _ = set(&self.tty, KDSKBMODE, K_OFF);
            set(&self.tty, KDSETMODE, KD_GRAPHICS)?;
            set(&self.any, VT_ACTIVATE, self.number.into())?;
            if wait_for(self.number, patience, || ()) {
                if !stay {
                    return Ok(());
                }
                self.lock = Some(Lock::new()?);
                // A switch that began before the lock still waits for our answer.
                self.refuse_leave();
                if active() == Some(self.number) && self.is_ours() {
                    return Ok(());
                }
                self.lock = None;
            }
            if Instant::now() > end {
                return Err(io::Errno::TIMEDOUT);
            }
        }
    }

    /// Whether nobody can take the terminal from the front.
    pub fn stays(&self) -> bool {
        self.lock.is_some()
    }

    /// Lets others switch terminals again.
    pub fn unlock(&mut self) {
        self.lock = None;
    }

    pub fn number(&self) -> u16 {
        self.number
    }

    /// Lets the switch away from us happen.
    pub fn allow_leave(&self) {
        let _ = set(&self.tty, VT_RELDISP, 1);
    }

    /// Forbids the switch away from us that somebody asked for.
    pub fn refuse_leave(&self) {
        let _ = set(&self.tty, VT_RELDISP, 0);
    }

    /// Says that we saw that we are back in front.
    pub fn confirm_return(&self) {
        let _ = set(&self.tty, VT_RELDISP, VT_ACKACQ);
    }

    /// Asks for another terminal, as Ctrl+Alt+F2 does.
    pub fn go_to(&self, number: u16) {
        let _ = set(&self.any, VT_ACTIVATE, number.into());
    }

    /// Lets every switch happen that anybody wants, until `stop` is set and the bell rung. In graphics
    /// mode the kernel does not switch on its own.
    pub fn stand_aside(&self, bell: &OwnedFd, stop: Arc<AtomicBool>) -> std::io::Result<JoinHandle<()>> {
        let (tty, bell) = (self.tty.try_clone()?, bell.try_clone()?);
        thread::Builder::new().name("terminal".to_owned()).spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let _ = poll(&mut [PollFd::new(&bell, PollFlags::IN)], None);
                if sys::take(&bell) & sys::RELEASE != 0 {
                    let _ = set(&tty, VT_RELDISP, 1);
                }
            }
        })
    }

    /// Whether no other program has taken the terminal over.
    fn is_ours(&self) -> bool {
        let mut mode = VtMode::default();
        // SAFETY: VT_GETMODE fills a `vt_mode`, which `VtMode` mirrors.
        unsafe { sys::value(&self.tty, VT_GETMODE, &mut mode) }.is_ok() && mode == OURS
    }

    /// Goes back to the terminal from before. The last picture stays until the other side draws.
    fn go_back(&self) {
        let Some(before) = self.before else { return };
        if active() != Some(self.number) {
            return;
        }
        self.go_to(before);
        // The kernel asks us by signal whether we agree; answering early does no harm.
        wait_for(before, Duration::from_secs(3), || self.allow_leave());
    }
}

impl Drop for Vt {
    fn drop(&mut self) {
        // Before anything else: with the lock nobody could leave, not even we.
        self.unlock();
        if !self.is_ours() {
            return;
        }
        self.go_back();
        let _ = set_mode(&self.tty, VtMode::default());
        let _ = set(&self.tty, KDSETMODE, KD_TEXT);
        let _ = set(&self.tty, KDSKBMODE, self.keyboard as usize);
    }
}
