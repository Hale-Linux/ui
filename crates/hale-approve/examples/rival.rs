//! What a program could do to keep the approval screen from being seen, for tests in a virtual machine:
//!
//!     rival switch TERMINAL        wants this terminal in front, all the time
//!     rival hold CARD UID          becomes UID, takes the monitors in the moment in which nobody owns them,
//!                                  and never lets go
//!     rival pass CARD UID          the same, but hands them on to a child and ends

use std::{
    ffi::CString,
    fs::{File, OpenOptions},
    io,
    os::fd::AsRawFd,
    thread::sleep,
    time::Duration,
};

const VT_ACTIVATE: libc::c_ulong = 0x5606;
const SET_MASTER: libc::c_ulong = 0x641e;

fn ask(file: &File, code: libc::c_ulong, value: libc::c_ulong) -> io::Result<()> {
    // SAFETY: both requests take a number or nothing.
    match unsafe { libc::ioctl(file.as_raw_fd(), code, value) } {
        -1 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let number = |s: &str| s.parse::<u32>().map_err(io::Error::other);
    match args.as_slice() {
        ["switch", terminal] => switch(number(terminal)?),
        [how @ ("hold" | "pass"), card, uid] => hold(card, number(uid)?, *how == "pass"),
        _ => Err(io::Error::other("usage: rival switch TERMINAL | hold CARD UID | pass CARD UID")),
    }
}

fn switch(terminal: u32) -> io::Result<()> {
    loop {
        // The number 0 stands for the terminal in front, so it is opened anew every time.
        let any = OpenOptions::new().read(true).write(true).open("/dev/tty0")?;
        ask(&any, VT_ACTIVATE, terminal.into())?;
        sleep(Duration::from_millis(1));
    }
}

fn hold(card: &str, uid: u32, pass: bool) -> io::Result<()> {
    // SAFETY: plain numbers; nothing else runs in this process yet.
    if uid != 0 && unsafe { libc::setgid(uid) != 0 || libc::setuid(uid) != 0 } {
        return Err(io::Error::last_os_error());
    }
    let path = CString::new(card)?;
    println!("waits");
    loop {
        // Whoever opens the device while nobody owns the monitors owns them.
        // SAFETY: the path is a string that ends with zero, and the descriptor belongs to nobody else.
        let fd = unsafe { libc::open(path.as_ptr(), libc::O_RDWR | libc::O_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: see above.
        let file = unsafe { <File as std::os::fd::FromRawFd>::from_raw_fd(fd) };
        if ask(&file, SET_MASTER, 0).is_err() {
            continue;
        }
        println!("owns the monitors");
        // SAFETY: there is only one thread; the child does nothing but sleep.
        if pass && unsafe { libc::fork() } != 0 {
            return Ok(());
        }
        loop {
            sleep(Duration::from_secs(3600));
        }
    }
}
