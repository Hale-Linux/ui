//! The few kernel calls that no crate offers, behind safe functions.

use rustix::{
    io,
    ioctl::{Ioctl, IoctlOutput, Opcode, ioctl},
};
use std::{
    ffi::{c_int, c_void},
    os::fd::{AsFd, AsRawFd, OwnedFd},
    sync::atomic::{AtomicI32, AtomicU8, Ordering},
};

struct Call {
    op: Opcode,
    arg: *mut c_void,
}

// SAFETY: only built by the functions below, which pair every opcode with an argument of its size.
unsafe impl Ioctl for Call {
    type Output = i32;
    const IS_MUTATING: bool = true;

    fn opcode(&self) -> Opcode {
        self.op
    }

    fn as_ptr(&mut self) -> *mut c_void {
        self.arg
    }

    unsafe fn output_from_ptr(out: IoctlOutput, _: *mut c_void) -> io::Result<i32> {
        Ok(out)
    }
}

/// An ioctl whose argument is a plain number or nothing.
///
/// # Safety
/// The driver behind `fd` must not take the argument of `op` for a pointer.
pub(super) unsafe fn number(fd: impl AsFd, op: Opcode, value: usize) -> io::Result<i32> {
    // SAFETY: the caller promises that the value is used as a number.
    unsafe { ioctl(fd, Call { op, arg: std::ptr::without_provenance_mut(value) }) }
}

/// An ioctl that reads or writes `value`.
///
/// # Safety
/// `op` must stand for a call whose argument points to a `T`, or to at most as many bytes.
pub(super) unsafe fn value<T: ?Sized>(fd: impl AsFd, op: Opcode, value: &mut T) -> io::Result<i32> {
    let arg = std::ptr::from_mut(value).cast();
    // SAFETY: the pointer is valid for the whole call and the caller promises that the sizes agree.
    unsafe { ioctl(fd, Call { op, arg }) }
}

/// Somebody else wants the display.
pub(super) const RELEASE: u8 = 1;
/// The display is ours again.
pub(super) const ACQUIRE: u8 = 2;
/// The program is asked to end.
pub(super) const END: u8 = 4;

static BELL: AtomicI32 = AtomicI32::new(-1);
static PENDING: AtomicU8 = AtomicU8::new(0);

const WATCHED: [(c_int, u8); 5] = [
    (libc::SIGUSR1, RELEASE),
    (libc::SIGUSR2, ACQUIRE),
    (libc::SIGTERM, END),
    (libc::SIGINT, END),
    (libc::SIGHUP, END),
];

extern "C" fn on_signal(signal: c_int) {
    // Only calls that are allowed inside a signal handler: two atomics and write(2).
    for (s, bit) in WATCHED {
        if s == signal {
            PENDING.fetch_or(bit, Ordering::SeqCst);
        }
    }
    let one = 1u64;
    // SAFETY: writes eight bytes from the stack; a closed descriptor only returns an error.
    unsafe { libc::write(BELL.load(Ordering::SeqCst), std::ptr::from_ref(&one).cast(), 8) };
}

/// Catches the signals of the terminal and the wish to end while it lives; the old handlers come back after.
pub(super) struct Signals {
    bell: OwnedFd,
    before: Vec<(c_int, libc::sigaction)>,
}

impl Signals {
    pub fn catch() -> io::Result<Self> {
        use rustix::event::{EventfdFlags, eventfd};
        let bell = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?;
        BELL.store(bell.as_raw_fd(), Ordering::SeqCst);
        PENDING.store(0, Ordering::SeqCst);
        let mut before = Vec::new();
        for (signal, _) in WATCHED {
            // SAFETY: both structures are plain data that sigaction fills or reads; the handler is
            // async-signal-safe.
            unsafe {
                let mut new: libc::sigaction = std::mem::zeroed();
                new.sa_sigaction = on_signal as extern "C" fn(c_int) as usize;
                new.sa_flags = libc::SA_RESTART;
                libc::sigemptyset(&mut new.sa_mask);
                let mut old: libc::sigaction = std::mem::zeroed();
                if libc::sigaction(signal, &new, &mut old) == 0 {
                    before.push((signal, old));
                }
            }
        }
        Ok(Self { bell, before })
    }

    pub fn bell(&self) -> &OwnedFd {
        &self.bell
    }

    /// What arrived since the last call, as a set of [`RELEASE`], [`ACQUIRE`] and [`END`].
    pub fn take(&self) -> u8 {
        take(&self.bell)
    }

    /// From now on only the terminal is listened to; the wish to end does again what it did before.
    pub fn only_terminal(&mut self) {
        let ends = |s: c_int| WATCHED.contains(&(s, END));
        self.before.extract_if(.., |b| ends(b.0)).for_each(|b| put_back(&b));
    }
}

/// See [`Signals::take`].
pub(super) fn take(bell: &OwnedFd) -> u8 {
    let mut count = [0; 8];
    let _ = rustix::io::read(bell, &mut count);
    PENDING.swap(0, Ordering::SeqCst)
}

fn put_back((signal, old): &(c_int, libc::sigaction)) {
    // SAFETY: exactly what sigaction returned for this signal.
    unsafe { libc::sigaction(*signal, old, std::ptr::null_mut()) };
}

impl Drop for Signals {
    fn drop(&mut self) {
        self.before.iter().for_each(put_back);
        BELL.store(-1, Ordering::SeqCst);
    }
}
