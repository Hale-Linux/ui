//! The login screen. greetd starts it without arguments; everything else it starts itself.

use hale_greeter::{
    desktop, keeper,
    screen::{Msg, Screen},
    system::{self, Computer},
    talk,
};
use hale_ui::{
    Lang, Mood, Options,
    kms::{self, Setup, Stay, Terminal},
};
use std::{
    fs,
    io::Write,
    process::ExitCode,
    thread,
    time::{Duration, Instant},
};

const USAGE: &str = "usage: hale-greeter [--session NAME]";
/// The desktop has this long to draw its first picture before ours goes.
const HANDOVER: Duration = Duration::from_secs(40);
/// The same for the screen that shows how the computer goes off.
const FAREWELL: Duration = Duration::from_secs(4);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] => keeper::run(),
        ["--screen"] => screen(),
        ["--session", name] if is_name(name) => desktop::run(name),
        ["--environment"] => desktop::tell_environment(),
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// The name of a file without a path.
fn is_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !name.starts_with('.')
}

fn screen() -> ExitCode {
    guard(true);
    // The end of greetd's session hangs up its terminal, at the very moment in which our last picture has to stay.
    // While the screen can be used, the toolkit listens to this signal itself.
    // SAFETY: plain numbers, before there is a second thread.
    unsafe { libc::signal(libc::SIGHUP, libc::SIG_IGN) };
    let Some(socket) = std::env::var_os("GREETD_SOCK") else {
        eprintln!("greetd did not say how to reach it (GREETD_SOCK)");
        return ExitCode::FAILURE;
    };
    let read = |path: &str| fs::read_to_string(path).unwrap_or_default();
    let layouts = system::layouts(&read("/etc/vconsole.conf"), &read("/etc/X11/xorg.conf.d/00-keyboard.conf"));
    let first = layouts[0].clone();
    let setup = Setup {
        terminal: Terminal::Session,
        layout: first.layout,
        variant: first.variant,
        pointer: true,
        grab: false,
        digits: true,
        keep_mode: true,
        end_when_left: false,
        switch_keys: true,
        patience: Some(Duration::from_secs(12)),
        sleep_after: Some(Duration::from_secs(10 * 60)),
        ..Setup::default()
    };
    let folder = std::env::var_os("HOME").unwrap_or_else(|| "/var/lib/greetd".into());
    let computer = Computer::new(folder.into(), layouts);
    let app = Screen::new(computer, move |sender| {
        let heard = move |heard| sender.send(Msg::Heard(heard));
        talk::start(socket.into(), heard).expect("a thread can be started")
    })
    .when_shown(|| tell(keeper::SHOWN));
    let options = Options { lang: Lang::detect(), mood: Mood::Night, still: false };
    match kms::run_and_stay(app, options, setup) {
        Ok((0, picture)) => {
            // From here on we belong to nobody: the keeper ends, and with it greetd's login session.
            guard(false);
            tell(keeper::STARTED);
            stay(&picture, HANDOVER);
            ExitCode::SUCCESS
        }
        Ok((kms::STOPPED, picture)) => {
            stay(&picture, FAREWELL);
            ExitCode::SUCCESS
        }
        Ok((code, _)) => {
            eprintln!("the login screen ended with {code}");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("the login screen cannot be shown: {e}");
            ExitCode::from(keeper::BLIND)
        }
    }
}

/// A word for the keeper.
fn tell(word: &str) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{word}").and_then(|()| out.flush());
}

/// Holds the last picture until another program has drawn over it.
fn stay(picture: &Stay, longest: Duration) {
    let end = Instant::now() + longest;
    while !picture.is_gone() && Instant::now() < end {
        thread::sleep(Duration::from_millis(100));
    }
}

/// Never leaves a password in a memory dump, and ends together with the keeper when `tied`.
fn guard(tied: bool) {
    // SAFETY: both calls take plain numbers and change nothing but this process.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
        libc::prctl(libc::PR_SET_PDEATHSIG, if tied { libc::SIGTERM } else { 0 });
    }
}
