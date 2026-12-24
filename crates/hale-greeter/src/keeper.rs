//! Keeps the login screen alive, and makes way for another one when it cannot be shown.
//!
//! greetd starts this program and waits for it: when it ends, greetd starts the desktop, or fails when
//! nobody has logged in. The screen itself is a process of its own, for two reasons. When it falls it is
//! started again without greetd noticing. And it can stay for the moment in which the desktop starts, so
//! that its last picture stands until the desktop draws.
//!
//! When it keeps falling, greetd ends too, and systemd starts the login screen of KDE in its place
//! (`data/greetd.conf`): a broken login screen must never lock anybody out of their computer.

use crate::journal;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    collections::VecDeque,
    io::{self, Read},
    process::{Child, ChildStdout, Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant},
};

/// The exit code of a screen that found no display to draw on.
pub const BLIND: u8 = 3;
/// What the screen prints when its first picture is there.
pub const SHOWN: &str = "shown";
/// What the screen prints when greetd has been told to start the desktop.
pub const STARTED: &str = "started";

/// So many falls within this time are too many.
const FALLS: usize = 3;
const WITHIN: Duration = Duration::from_secs(10 * 60);
/// A screen without a picture after this time will never have one.
const PATIENCE: Duration = Duration::from_secs(90);

#[derive(Debug, PartialEq, Eq)]
enum End {
    Started,
    Fell,
    Blind,
}

/// What greetd starts.
pub fn run() -> ExitCode {
    let _ = journal::take_over("hale-greeter");
    let screen = || Command::new(std::env::current_exe()?).arg("--screen").spawn_told();
    if keep(screen, PATIENCE) {
        return ExitCode::SUCCESS;
    }
    show_text();
    // systemd starts the other login screen when greetd fails, and greetd fails when we end like this.
    eprintln!("the login screen cannot be shown, making way for another one");
    ExitCode::FAILURE
}

/// Starts the screen again and again. Returns whether somebody has logged in, or `false` to give up.
fn keep(screen: impl Fn() -> io::Result<(Child, ChildStdout)>, patience: Duration) -> bool {
    let mut falls = VecDeque::new();
    loop {
        match screen().and_then(|(child, told)| watch(child, told, patience)) {
            Ok(End::Started) => return true,
            Ok(End::Blind) => return false,
            Ok(End::Fell) => {}
            Err(e) => eprintln!("the login screen cannot be started: {e}"),
        }
        falls.push_back(Instant::now());
        falls.retain(|f: &Instant| f.elapsed() < WITHIN);
        if falls.len() >= FALLS {
            return false;
        }
        thread::sleep(Duration::from_millis(300));
    }
}

/// Waits until the screen ends, or until the desktop may start.
fn watch(mut screen: Child, mut told: ChildStdout, patience: Duration) -> io::Result<End> {
    let (mut said, mut shown, start) = (Vec::new(), false, Instant::now());
    loop {
        let left = patience.saturating_sub(start.elapsed());
        let left = Timespec { tv_sec: left.as_secs() as i64, tv_nsec: left.subsec_nanos().into() };
        match poll(&mut [PollFd::new(&told, PollFlags::IN)], (!shown).then_some(&left)) {
            Ok(0) => {
                eprintln!("the login screen has no picture after {} s", patience.as_secs());
                screen.kill()?;
                screen.wait()?;
                return Ok(End::Blind);
            }
            Err(rustix::io::Errno::INTR) => continue,
            ready => ready?,
        };
        let mut part = [0; 64];
        match told.read(&mut part)? {
            0 => break,
            n => said.extend_from_slice(&part[..n]),
        }
        while let Some(end) = said.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = said.drain(..=end).collect();
            if line == format!("{STARTED}\n").into_bytes() {
                return Ok(End::Started);
            }
            if line == format!("{SHOWN}\n").into_bytes() {
                println!("the login screen is shown");
                shown = true;
            }
        }
    }
    let status = screen.wait()?;
    eprintln!("the login screen ended: {status}");
    Ok(if status.code() == Some(BLIND.into()) { End::Blind } else { End::Fell })
}

trait Told {
    fn spawn_told(&mut self) -> io::Result<(Child, ChildStdout)>;
}

impl Told for Command {
    /// Starts a program whose output we read.
    fn spawn_told(&mut self) -> io::Result<(Child, ChildStdout)> {
        let mut child = self.stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
        let told = child.stdout.take().ok_or_else(|| io::Error::other("the screen has no output"))?;
        Ok((child, told))
    }
}

/// Makes sure that the terminal shows text again and that its keyboard writes: a screen that was killed
/// could not do that itself.
fn show_text() {
    const KDSETMODE: libc::c_ulong = 0x4B3A;
    const KDSKBMODE: libc::c_ulong = 0x4B45;
    const KD_TEXT: libc::c_ulong = 0;
    const K_UNICODE: libc::c_ulong = 3;
    let Ok(terminal) = std::fs::File::options().read(true).write(true).open("/dev/tty") else { return };
    let fd = std::os::fd::AsRawFd::as_raw_fd(&terminal);
    // SAFETY: both take a plain number; on anything but a terminal they fail without any effect.
    unsafe {
        libc::ioctl(fd, KDSETMODE as _, KD_TEXT);
        libc::ioctl(fd, KDSKBMODE as _, K_UNICODE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    /// Plays screens that do what these shell lines say, one after the other, and counts them.
    fn play(lines: &'static [&'static str], patience: Duration) -> (bool, usize) {
        let count = Rc::new(Cell::new(0));
        let ours = count.clone();
        let screen = move || {
            let line = lines[ours.get().min(lines.len() - 1)];
            ours.set(ours.get() + 1);
            Command::new("/bin/sh").args(["-c", line]).spawn_told()
        };
        (keep(screen, patience), count.get())
    }

    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn after_three_falls_another_login_screen_gets_its_turn() {
        assert_eq!(play(&["echo shown; kill -SEGV $$"], LONG), (false, 3));
        assert_eq!(play(&["exit 1"], LONG), (false, 3));
    }

    #[test]
    fn a_fall_or_two_do_not_matter() {
        assert_eq!(play(&["kill -SEGV $$", "echo shown; exit 9", "echo shown; echo started"], LONG), (true, 3));
    }

    #[test]
    fn without_a_display_it_does_not_try_again() {
        assert_eq!(play(&["exit 3"], LONG), (false, 1));
    }

    #[test]
    fn a_screen_that_hangs_is_given_up() {
        let start = Instant::now();
        assert_eq!(play(&["exec sleep 60"], Duration::from_millis(200)), (false, 1));
        assert!(start.elapsed() < Duration::from_secs(10));
        // Once there is a picture, it may stay for ever.
        assert_eq!(play(&["echo shown; sleep 1; echo started"], Duration::from_millis(200)), (true, 1));
    }
}
