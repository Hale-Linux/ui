//! Starts the desktop, or a command line, as the person who has just logged in.

use crate::journal;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::{FdFlags, fcntl_setfd},
};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs,
    io::{self, BufRead, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{
            ffi::{OsStrExt, OsStringExt},
            process::CommandExt,
        },
    },
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::{Duration, Instant},
};

/// Where the package puts us.
const OURSELVES: &str = "/usr/libexec/hale/hale-greeter";
const SESSIONS: &str = "/usr/share/wayland-sessions";
const PLASMA: &str = "/usr/bin/startplasma-wayland";
/// How long the person's own shell may take to tell its environment.
const PATIENCE: Duration = Duration::from_secs(5);
const PIPE: &str = "HALE_ENVIRONMENT_FD";

/// The words greetd starts as the person.
pub fn command() -> Vec<String> {
    [OURSELVES, "--session", "plasma"].map(str::to_owned).into()
}

/// What PAM and logind should know about the session before it is opened.
pub fn environment() -> Vec<String> {
    ["XDG_SESSION_TYPE=wayland", "XDG_SESSION_DESKTOP=KDE", "XDG_CURRENT_DESKTOP=KDE", "DESKTOP_SESSION=plasma"]
        .map(str::to_owned)
        .into()
}

/// A program of `/usr/share/wayland-sessions`.
#[derive(Debug, PartialEq, Eq)]
struct Session {
    words: Vec<String>,
    desktop: Option<String>,
}

/// Becomes the desktop with this name. Only returns when that is impossible.
pub fn run(name: &str) -> ExitCode {
    let _ = journal::take_over("hale-desktop");
    let file = Path::new(SESSIONS).join(name).with_extension("desktop");
    let session = fs::read_to_string(&file).ok().as_deref().and_then(session).unwrap_or_else(|| {
        eprintln!("{} cannot be read, starting {PLASMA}", file.display());
        Session { words: vec![PLASMA.into()], desktop: Some("KDE".into()) }
    });
    let mut env = own_environment();
    for (name, value) in environment().iter().filter_map(|e| e.split_once('=')) {
        env.insert(name.into(), value.into());
    }
    if let Some(desktop) = session.desktop {
        env.insert("XDG_CURRENT_DESKTOP".into(), desktop.into());
    }
    let error = Command::new(&session.words[0]).args(&session.words[1..]).env_clear().envs(env).exec();
    eprintln!("{} cannot be started: {error}", session.words[0]);
    ExitCode::FAILURE
}

/// Reads the two lines of a desktop file that matter here.
fn session(file: &str) -> Option<Session> {
    let main = file.split("\n[").find(|part| part.trim_start_matches('[').starts_with("Desktop Entry]"))?;
    let value =
        |key: &str| main.lines().find_map(|l| l.strip_prefix(key)?.trim_start().strip_prefix('=')).map(str::trim);
    let words = split(value("Exec")?)?;
    let names = value("DesktopNames").map(|n| n.trim_end_matches(';').replace(';', ":")).filter(|n| !n.is_empty());
    Some(Session { words, desktop: names })
}

/// Splits a command the way the desktop entry specification says; `%U` and its like stand for nothing.
fn split(command: &str) -> Option<Vec<String>> {
    let (mut words, mut word, mut open, mut quoted) = (Vec::new(), String::new(), false, false);
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => (quoted, open) = (!quoted, true),
            '\\' if quoted => word.push(chars.next()?),
            '%' if !quoted => {
                if chars.next()? == '%' {
                    word.push('%');
                    open = true;
                }
            }
            c if c.is_whitespace() && !quoted => {
                if open {
                    words.push(std::mem::take(&mut word));
                }
                open = false;
            }
            c => {
                word.push(c);
                open = true;
            }
        }
    }
    if open {
        words.push(word);
    }
    (!quoted && !words.is_empty()).then_some(words)
}

type Environment = BTreeMap<OsString, OsString>;

/// The environment of the person's login shell: what they set in `~/.profile`, `config.fish` and the
/// like is valid in the desktop too. Without an answer in time the one we have is good enough.
fn own_environment() -> Environment {
    let ours: Environment = std::env::vars_os().collect();
    let Some(shell) = ours.get(OsStr::new("SHELL")).filter(|s| Path::new(s).is_absolute()) else { return ours };
    match ask_shell(shell) {
        Ok(theirs) => merge(ours, theirs),
        Err(e) => {
            eprintln!("{} did not tell its environment: {e}", Path::new(shell).display());
            ours
        }
    }
}

/// What the shell sets counts, except for what describes this very session.
fn merge(ours: Environment, theirs: Environment) -> Environment {
    const SESSION: [&str; 14] = [
        "USER",
        "LOGNAME",
        "HOME",
        "SHELL",
        "XDG_SEAT",
        "XDG_VTNR",
        "XDG_SESSION_ID",
        "XDG_SESSION_TYPE",
        "XDG_SESSION_CLASS",
        "XDG_SESSION_DESKTOP",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "XAUTHORITY",
        "TERM",
    ];
    const SHELL_ONLY: [&str; 6] = ["SHLVL", "PWD", "OLDPWD", "_", PIPE, "GREETD_SOCK"];
    let is = |list: &[&str], name: &OsStr| list.iter().any(|n| OsStr::new(n) == name);
    let mut all: Environment = theirs.into_iter().filter(|(n, _)| !is(&SESSION, n)).collect();
    all.extend(ours.into_iter().filter(|(n, _)| is(&SESSION, n)));
    all.retain(|n, _| !is(&SHELL_ONLY, n));
    all
}

fn ask_shell(shell: &OsStr) -> io::Result<Environment> {
    let (read, write) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC)?;
    fcntl_setfd(&write, FdFlags::empty())?;
    let ourselves = std::env::current_exe().unwrap_or_else(|_| PathBuf::from(OURSELVES));
    let ask = format!("{} --environment", ourselves.display());
    let mut child = Command::new(shell)
        .args(["-l", "-c", &ask])
        .env(PIPE, write.as_raw_fd().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn()?;
    drop(write);
    let told = read_until(read, Instant::now() + PATIENCE);
    if told.is_err() {
        // The whole group: a shell that waits for something has started that itself.
        // SAFETY: plain numbers; the child was not waited for, so its number is still its own.
        unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
    }
    child.wait()?;
    let told = told?;
    let all: Environment = told
        .split(|b| *b == 0)
        .filter_map(|e| {
            let at = e.iter().position(|b| *b == b'=')?;
            Some((OsString::from_vec(e[..at].to_vec()), OsString::from_vec(e[at + 1..].to_vec())))
        })
        .collect();
    if all.contains_key(OsStr::new("PATH")) { Ok(all) } else { Err(io::Error::other("it said nothing")) }
}

fn read_until(pipe: OwnedFd, end: Instant) -> io::Result<Vec<u8>> {
    let mut pipe = fs::File::from(pipe);
    let (mut all, mut part) = (Vec::new(), [0; 4096]);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let time = Timespec { tv_sec: left.as_secs() as i64, tv_nsec: left.subsec_nanos().into() };
        if poll(&mut [PollFd::new(&pipe, PollFlags::IN)], Some(&time))? == 0 {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match pipe.read(&mut part)? {
            0 => return Ok(all),
            n => all.extend_from_slice(&part[..n]),
        }
        // The last entry is an empty one: whatever the shell left running may keep the pipe open.
        if all.ends_with(b"\0\0") {
            return Ok(all);
        }
    }
}

/// Runs inside the person's shell and tells its environment through the pipe.
pub fn tell_environment() -> ExitCode {
    let Some(fd) = std::env::var(PIPE).ok().and_then(|n| n.parse::<i32>().ok()).filter(|n| *n > 2) else {
        eprintln!("this is only for hale-greeter itself");
        return ExitCode::from(2);
    };
    let mut all = Vec::new();
    for (name, value) in std::env::vars_os() {
        all.extend_from_slice(name.as_bytes());
        all.push(b'=');
        all.extend_from_slice(value.as_bytes());
        all.push(0);
    }
    all.push(0);
    // SAFETY: the number was made for us by `ask_shell` and nobody else in this process uses it.
    let mut pipe = unsafe { fs::File::from_raw_fd(fd) };
    if pipe.write_all(&all).is_ok() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// After a login in text: the desktop may still work, although the login screen did not.
pub fn after_text() -> ExitCode {
    let turkish = hale_ui::Lang::detect() == hale_ui::Lang::Tr;
    println!(
        "\n{}",
        if turkish {
            "Masaüstünü açmak için Enter'a bas. Komut satırı için k yaz ve Enter'a bas."
        } else {
            "Press Enter to open the desktop. For a command line type c and press Enter."
        }
    );
    let mut line = String::new();
    let read = io::stdin().lock().read_line(&mut line);
    if read.is_ok_and(|n| n > 0) && line.trim().is_empty() {
        return run("plasma");
    }
    let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/bash".into());
    let name = Path::new(&shell).file_name().unwrap_or(OsStr::new("sh"));
    let mut login = OsString::from("-");
    login.push(name);
    let error = Command::new(&shell).arg0(login).exec();
    eprintln!("{}: {error}", Path::new(&shell).display());
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_desktop_file_of_plasma_is_understood() {
        let file = "[Desktop Entry]\n\
            Exec=/usr/libexec/plasma-dbus-run-session-if-needed /usr/bin/startplasma-wayland\n\
            TryExec=/usr/bin/startplasma-wayland\nDesktopNames=KDE\nName=Plasma (Wayland)\n";
        let want = ["/usr/libexec/plasma-dbus-run-session-if-needed", "/usr/bin/startplasma-wayland"];
        assert_eq!(session(file), Some(Session { words: want.map(str::to_owned).into(), desktop: Some("KDE".into()) }));
        assert_eq!(session("[Desktop Action x]\nExec=/bin/false\n"), None);
        assert_eq!(split("a \"b c\" d%%e %U"), Some(vec!["a".into(), "b c".into(), "d%e".into()]));
        assert_eq!(split("a \"b"), None);
        assert_eq!(split("  "), None);
    }

    #[test]
    fn the_shell_cannot_change_what_the_session_is() {
        let map = |list: &[(&str, &str)]| -> Environment { list.iter().map(|(n, v)| (n.into(), v.into())).collect() };
        let ours = map(&[("HOME", "/home/deniz"), ("PATH", "/usr/bin"), ("XDG_SESSION_ID", "3"), ("LANG", "C")]);
        let theirs = map(&[("HOME", "/tmp"), ("PATH", "/home/deniz/bin:/usr/bin"), ("SHLVL", "1"), ("EDITOR", "vim")]);
        let want = map(&[
            ("HOME", "/home/deniz"),
            ("PATH", "/home/deniz/bin:/usr/bin"),
            ("XDG_SESSION_ID", "3"),
            ("EDITOR", "vim"),
        ]);
        assert_eq!(merge(ours, theirs), want);
    }
}
