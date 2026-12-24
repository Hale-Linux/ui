//! `hale-auth` stays in the session and answers polkit. It starts itself with `--window` for every question,
//! and under the name `hale-askpass` it answers `sudo -A` and `ssh`.

use hale_auth::{
    agent,
    asker::Places,
    askpass::{self, Wish},
    helper::{self, Heard, Helper},
    mood,
    order::{Order, Outcome, Waiting},
    window::{Msg, Person, Talk, Window},
};
use hale_ui::{
    Lang, Options, Secret, Sender,
    wayland::{self, Surface},
};
use std::{
    ffi::CStr,
    io::{self, BufRead, IsTerminal, Write},
    process::ExitCode,
    sync::mpsc,
    thread,
};
use zeroize::Zeroizing;

/// The name of the surface, for the rules of the desktop.
const NAME: &str = "hale-auth";

fn main() -> ExitCode {
    let mut args = std::env::args();
    let name = args.next().unwrap_or_default();
    let args: Vec<String> = args.collect();
    protect();
    let done = if name.rsplit('/').next() == Some("hale-askpass") {
        answer(&args.join(" "))
    } else {
        match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            [] => stay(),
            ["--window"] => window(),
            _ => {
                eprintln!("usage: hale-auth\n       hale-askpass QUESTION");
                return ExitCode::from(64);
            }
        }
    };
    done.unwrap_or_else(|e| {
        eprintln!("hale-auth: {e}");
        ExitCode::FAILURE
    })
}

/// No memory dump with a password in it, and no other program of the person may look into this one.
fn protect() {
    let none = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
    // SAFETY: plain numbers and a value that lives as long as the call.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
        libc::setrlimit(libc::RLIMIT_CORE, &none);
    }
}

fn options() -> Options {
    let still = std::env::var("HALE_UI_STILL").is_ok_and(|v| v == "1");
    Options { lang: Lang::detect(), mood: mood::detect(), still }
}

fn show(window: Window) -> io::Result<i32> {
    wayland::run(window, options(), Surface::Overlay { name: NAME.into() })
}

/// The agent.
fn stay() -> io::Result<ExitCode> {
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let window = vec![std::env::current_exe()?.into_os_string(), "--window".into()];
    let setup = agent::Setup {
        bus: set("HALE_AUTH_BUS").unwrap_or_default(),
        window,
        session: set("HALE_AUTH_SESSION"),
        locale: ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set).unwrap_or_else(|| "C.UTF-8".into()),
    };
    agent::run(setup)?;
    Ok(ExitCode::SUCCESS)
}

/// One question of polkit. The agent writes it to our input, and keeps that open as long as it wants an answer.
fn window() -> io::Result<ExitCode> {
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    let order: Order = serde_json::from_str(&line)?;
    let people = people(&order.people);
    if people.is_empty() {
        eprintln!("hale-auth: nobody can answer {}", order.action);
        tell(Outcome::Failed);
        return Ok(ExitCode::FAILURE);
    }
    let asker = order.asking().and_then(|pid| Places::default().find(pid));
    let window = Window::new(&order, asker.as_ref(), people, talk(order.cookie.clone()), tell);
    Ok(ExitCode::from(show(window)? as u8))
}

/// Tells the agent how it went. It may be gone already.
fn tell(outcome: Outcome) {
    let mut out = io::stdout();
    let _ = writeln!(out, "{}", outcome.word()).and_then(|()| out.flush());
}

/// Everybody whose password would do, the person who sits here first.
fn people(uids: &[u32]) -> Vec<Person> {
    let me = rustix::process::getuid().as_raw();
    let mut all: Vec<Person> = uids.iter().filter_map(|uid| person(*uid, me)).collect();
    all.sort_by_key(|p| (!p.me, p.login == "root"));
    all.dedup_by(|a, b| a.login == b.login);
    all
}

fn person(uid: u32, me: u32) -> Option<Person> {
    let mut buffer = vec![0; 16 * 1024];
    // SAFETY: all pointers belong to values that outlive the call; the strings are copied before the buffer goes.
    unsafe {
        let mut entry = std::mem::zeroed::<libc::passwd>();
        let mut found = std::ptr::null_mut();
        if libc::getpwuid_r(uid, &mut entry, buffer.as_mut_ptr(), buffer.len(), &mut found) != 0 || found.is_null() {
            return None;
        }
        let text = |p: *const libc::c_char| match p.is_null() {
            true => String::new(),
            false => CStr::from_ptr(p).to_string_lossy().into_owned(),
        };
        let login = text(entry.pw_name);
        let full = hale_told::clean(text(entry.pw_gecos).split(',').next().unwrap_or_default());
        let name = if full.is_empty() { login.clone() } else { full };
        Some(Person { login, name, me: uid == me })
    }
}

/// Connects the window with polkit's helper: one thread listens, one hands over what was typed.
fn talk(cookie: String) -> Talk {
    let mut follows = false;
    Box::new(move |person: &Person, number: u32, sender: Sender<Msg>| {
        if !std::mem::replace(&mut follows, true) {
            follow(sender.clone());
        }
        let (mut mouth, mut ear) = match Helper::start(helper::SOCKET.into(), &person.login, &cookie) {
            Ok(helper) => helper.split(),
            Err(e) => {
                eprintln!("hale-auth: polkit's helper cannot be started: {e}");
                return None;
            }
        };
        let (send, answers) = mpsc::channel::<Secret>();
        let hears = thread::Builder::new().name("hears".into()).spawn(move || {
            loop {
                let heard = ear.listen();
                let over = matches!(heard, Heard::Over(_));
                sender.send(Msg::Heard(number, heard));
                if over {
                    break;
                }
            }
        });
        let speaks = thread::Builder::new().name("speaks".into()).spawn(move || {
            for answer in answers {
                if let Err(e) = mouth.answer(&answer) {
                    eprintln!("hale-auth: polkit's helper does not listen: {e}");
                    break;
                }
            }
        });
        (hears.is_ok() && speaks.is_ok()).then_some(send)
    })
}

/// Hears from the agent how many others wait, and that nobody wants to know any more.
fn follow(sender: Sender<Msg>) {
    let follows = thread::Builder::new().name("agent".into()).spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if let Ok(Waiting { waiting }) = serde_json::from_str(&line) {
                sender.send(Msg::Waiting(waiting));
            }
        }
        sender.send(Msg::TakenBack);
    });
    if let Err(e) = follows {
        eprintln!("hale-auth: {e}");
    }
}

/// For sudo and ssh: the answer goes to our output, and an exit code other than 0 means no.
fn answer(prompt: &str) -> io::Result<ExitCode> {
    if io::stdout().is_terminal() {
        return Err(io::Error::other(
            "the answer would be readable on this terminal; sudo -A and ssh start this program",
        ));
    }
    let wish = Wish::from_ssh(std::env::var("SSH_ASKPASS_PROMPT").ok().as_deref());
    let asker = rustix::process::getppid().and_then(|p| Places::default().find(p.as_raw_nonzero().get() as u32));
    let window = askpass::window(prompt, wish, asker.as_ref(), move |outcome, secret| {
        if outcome == Outcome::Granted && wish == Wish::Answer {
            // In one piece, so that no copy stays behind in a buffer.
            let mut line = Zeroizing::new(Vec::with_capacity(secret.reveal().len() + 1));
            line.extend_from_slice(secret.reveal().as_bytes());
            line.push(b'\n');
            let mut rest = line.as_slice();
            while !rest.is_empty() {
                match rustix::io::write(rustix::stdio::stdout(), rest) {
                    Ok(n) => rest = &rest[n..],
                    Err(rustix::io::Errno::INTR) => {}
                    Err(_) => break,
                }
            }
        }
    });
    Ok(ExitCode::from(show(window)? as u8))
}
