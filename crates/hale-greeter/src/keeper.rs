//! Keeps the login screen alive, and keeps a way in when it cannot be shown.
//!
//! greetd starts this program and waits for it: when it ends, greetd starts the desktop, or fails when
//! nobody has logged in. The screen itself is a process of its own, for two reasons. When it falls it is
//! started again without greetd noticing, and when it keeps falling there is a login in text on the same
//! terminal. And it can stay for the moment in which the desktop starts, so that its last picture stands
//! until the desktop draws.

use crate::journal::{self, Terminal};
use hale_ui::Lang;
use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader},
    os::unix::process::CommandExt,
    process::{Command, ExitCode, Stdio},
    thread,
    time::{Duration, Instant},
};

/// The exit code of a screen that found no display to draw on.
pub const BLIND: u8 = 3;
/// What the screen prints when greetd has been told to start the desktop.
pub const STARTED: &str = "started";

const AGREETY: &str = "/usr/bin/agreety";
/// So many falls within this time are too many.
const FALLS: usize = 3;
const WITHIN: Duration = Duration::from_secs(60);

enum End {
    Started,
    Fell,
    Blind,
}

/// What greetd starts.
pub fn run() -> ExitCode {
    let terminal = journal::take_over("hale-greeter");
    let mut falls = VecDeque::new();
    loop {
        match watch() {
            Ok(End::Started) => return ExitCode::SUCCESS,
            Ok(End::Blind) => break,
            Ok(End::Fell) => {}
            Err(e) => eprintln!("the login screen cannot be started: {e}"),
        }
        falls.push_back(Instant::now());
        falls.retain(|f: &Instant| f.elapsed() < WITHIN);
        if falls.len() >= FALLS {
            break;
        }
        thread::sleep(Duration::from_millis(300));
    }
    eprintln!("the login screen cannot be shown, going on in text");
    text(terminal)
}

/// Starts the screen and waits until it ends, or until the desktop may start.
fn watch() -> io::Result<End> {
    let mut screen =
        Command::new(std::env::current_exe()?).arg("--screen").stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
    if let Some(told) = screen.stdout.take() {
        for line in BufReader::new(told).lines() {
            if line? == STARTED {
                return Ok(End::Started);
            }
        }
    }
    let status = screen.wait()?;
    eprintln!("the login screen ended: {status}");
    Ok(if status.code() == Some(BLIND.into()) { End::Blind } else { End::Fell })
}

/// Hands the terminal to the login in text that comes with greetd.
fn text(terminal: io::Result<Terminal>) -> ExitCode {
    if let Err(e) = terminal.and_then(Terminal::restore) {
        eprintln!("the terminal cannot be used: {e}");
    }
    show_text();
    // Colours off, cursor to the start, everything wiped.
    print!("\x1b[0m\x1b[H\x1b[2J\x1b[3J");
    println!(
        "{}\n",
        if Lang::detect() == Lang::Tr {
            "Oturum açma ekranı gösterilemiyor. Kullanıcı adını (login) ve parolanı (password) yazarak girebilirsin."
        } else {
            "The login screen cannot be shown. You can log in here with your user name and password."
        }
    );
    let ourselves = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let error = Command::new(AGREETY).args(["--cmd", &format!("{ourselves} --after-text")]).exec();
    eprintln!("{AGREETY} cannot be started: {error}");
    ExitCode::FAILURE
}

/// Makes sure that the terminal shows text again and that its keyboard writes: a screen that was killed
/// could not do that itself.
fn show_text() {
    const KDSETMODE: libc::c_ulong = 0x4B3A;
    const KDSKBMODE: libc::c_ulong = 0x4B45;
    const KD_TEXT: libc::c_ulong = 0;
    const K_UNICODE: libc::c_ulong = 3;
    // SAFETY: both take a plain number; on anything but a terminal they fail without any effect.
    unsafe {
        libc::ioctl(0, KDSETMODE as _, KD_TEXT);
        libc::ioctl(0, KDSKBMODE as _, K_UNICODE);
    }
}
