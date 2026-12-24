//! Display and input devices for a program that is not root: the seat manager (systemd-logind, through
//! libseat) opens them for the login session that is in front, and takes them away when another one is.

use rustix::io::Errno;
use std::{
    cell::{Cell, RefCell},
    ffi::{CString, c_char, c_int, c_void},
    io,
    os::{
        fd::{BorrowedFd, FromRawFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
    ptr::null_mut,
    time::{Duration, Instant},
};

type Told = extern "C" fn(*mut c_void, *mut c_void);

#[repr(C)]
struct Listener {
    enabled: Told,
    disabled: Told,
}

#[link(name = "seat")]
unsafe extern "C" {
    fn libseat_open_seat(listener: *const Listener, data: *mut c_void) -> *mut c_void;
    fn libseat_disable_seat(seat: *mut c_void) -> c_int;
    fn libseat_close_seat(seat: *mut c_void) -> c_int;
    fn libseat_open_device(seat: *mut c_void, path: *const c_char, fd: *mut c_int) -> c_int;
    fn libseat_close_device(seat: *mut c_void, device: c_int) -> c_int;
    fn libseat_switch_session(seat: *mut c_void, session: c_int) -> c_int;
    fn libseat_get_fd(seat: *mut c_void) -> c_int;
    fn libseat_dispatch(seat: *mut c_void, timeout: c_int) -> c_int;
    fn libseat_set_log_level(level: c_int);
}

/// What the seat manager said last, and what was said since somebody asked.
#[derive(Default)]
struct News {
    active: Cell<bool>,
    came: Cell<bool>,
    left: Cell<bool>,
}

extern "C" fn on_enable(_: *mut c_void, news: *mut c_void) {
    // SAFETY: `news` is the box that lives as long as the seat; both only use it on one thread.
    let news = unsafe { &*news.cast::<News>() };
    news.active.set(true);
    news.came.set(true);
}

extern "C" fn on_disable(_: *mut c_void, news: *mut c_void) {
    // SAFETY: as above.
    let news = unsafe { &*news.cast::<News>() };
    news.active.set(false);
    news.left.set(true);
}

static LISTENER: Listener = Listener { enabled: on_enable, disabled: on_disable };

struct Lent {
    path: PathBuf,
    number: c_int,
    fd: OwnedFd,
    users: usize,
}

/// This program's login session, as the one that controls the display.
pub(super) struct Session {
    seat: Cell<*mut c_void>,
    news: Box<News>,
    lent: RefCell<Vec<Lent>>,
}

impl Session {
    /// Asks for control. Fails when the program does not belong to a session with a seat, or when
    /// another program of the session has the control already.
    pub fn open() -> io::Result<Self> {
        let news = Box::<News>::default();
        // SAFETY: the listener is static, and the box outlives the seat, see `close`.
        let seat = unsafe {
            libseat_set_log_level(1);
            libseat_open_seat(&LISTENER, std::ptr::from_ref(&*news).cast_mut().cast())
        };
        if seat.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { seat: Cell::new(seat), news, lent: RefCell::default() })
    }

    /// Whether the session is in front.
    pub fn is_active(&self) -> bool {
        self.news.active.get()
    }

    /// Something to wait on: readable when [`Session::news`] has something.
    pub fn bell(&self) -> Option<BorrowedFd<'_>> {
        // SAFETY: the seat is open, and so is its connection while `self` is borrowed: `close` is only
        // called by whoever owns the display, never while it waits.
        (!self.seat.get().is_null()).then(|| unsafe {
            let fd = libseat_get_fd(self.seat.get());
            (fd >= 0).then(|| BorrowedFd::borrow_raw(fd))
        })?
    }

    /// Whether the display was taken away and whether it came back, since the last call.
    pub fn news(&self) -> (bool, bool) {
        if !self.seat.get().is_null() {
            // SAFETY: the seat is open. The callbacks only write into `news`.
            if unsafe { libseat_dispatch(self.seat.get(), 0) } < 0 && self.is_active() {
                eprintln!("display: the seat manager is gone: {}", io::Error::last_os_error());
                self.news.active.set(false);
                self.news.left.set(true);
            }
        }
        let (left, came) = (self.news.left.take(), self.news.came.take());
        // Away and back at once, or the other way round: only the end counts.
        (left || (came && !self.is_active()), came && self.is_active())
    }

    /// Waits until the session is in front.
    pub fn wait(&self, limit: Option<Duration>, mut stop: impl FnMut() -> bool) -> io::Result<()> {
        let start = Instant::now();
        while !self.is_active() {
            // SAFETY: the seat is open.
            if unsafe { libseat_dispatch(self.seat.get(), 100) } < 0 {
                return Err(io::Error::last_os_error());
            }
            if stop() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if limit.is_some_and(|l| start.elapsed() > l) {
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
        self.news.came.set(false);
        Ok(())
    }

    /// Tells the seat manager that nothing is used any more: somebody else may have the display.
    pub fn allow_leave(&self) {
        if !self.seat.get().is_null() {
            // SAFETY: the seat is open.
            unsafe { libseat_disable_seat(self.seat.get()) };
        }
    }

    /// Brings another session or terminal to the front.
    pub fn go_to(&self, terminal: u16) {
        if !self.seat.get().is_null() {
            // SAFETY: the seat is open.
            unsafe { libseat_switch_session(self.seat.get(), terminal.into()) };
        }
    }

    /// Opens a device. A display that is open already is shared; an input device is not, because each
    /// of its events arrives only once.
    pub fn lend(&self, path: &Path) -> rustix::io::Result<(OwnedFd, i32)> {
        let mut lent = self.lent.borrow_mut();
        if let Some(l) = lent.iter_mut().find(|l| l.path == path) {
            if path.starts_with("/dev/input") {
                return Err(Errno::BUSY);
            }
            let fd = rustix::io::fcntl_dupfd_cloexec(&l.fd, 3)?;
            l.users += 1;
            return Ok((fd, l.number));
        }
        if self.seat.get().is_null() || !self.is_active() {
            return Err(Errno::ACCESS);
        }
        let name = CString::new(path.as_os_str().as_bytes()).map_err(|_| Errno::INVAL)?;
        let mut fd = -1;
        // SAFETY: the seat is open, the name ends with a zero, and the descriptor is ours afterwards.
        let (number, fd) = unsafe {
            let number = libseat_open_device(self.seat.get(), name.as_ptr(), &mut fd);
            if number < 0 || fd < 0 {
                let e = io::Error::last_os_error();
                return Err(Errno::from_io_error(&e).unwrap_or(Errno::ACCESS));
            }
            (number, OwnedFd::from_raw_fd(fd))
        };
        let copy = rustix::io::fcntl_dupfd_cloexec(&fd, 3)?;
        lent.push(Lent { path: path.to_owned(), number, fd, users: 1 });
        Ok((copy, number))
    }

    /// Gives a device back that [`Session::lend`] opened.
    pub fn take_back(&self, number: i32) {
        let mut lent = self.lent.borrow_mut();
        let Some(i) = lent.iter().position(|l| l.number == number) else { return };
        lent[i].users -= 1;
        if lent[i].users == 0 {
            if !self.seat.get().is_null() {
                // SAFETY: the seat is open and `number` came from it. The descriptor is closed after.
                unsafe { libseat_close_device(self.seat.get(), number) };
            }
            lent.remove(i);
        }
    }

    /// Gives the control back. Devices that are still open stay open, but nothing can be changed with
    /// them any more.
    pub fn close(&self) {
        let seat = self.seat.replace(null_mut());
        if !seat.is_null() {
            self.news.active.set(false);
            // SAFETY: the seat is open and nobody uses it after this, because the pointer is gone.
            unsafe { libseat_close_seat(seat) };
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}
