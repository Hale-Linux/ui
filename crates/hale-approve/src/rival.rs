//! A program that keeps the monitors for itself while the approval screen needs them.
//!
//! Between two terminals there is a moment in which nobody owns the monitors, and whoever opens the display
//! device first owns them then. The person's programs may open it, because the window manager has to. Such a
//! program sees nothing and answers nothing, but it could keep the screen dark and a request secret. So it is
//! ended, and the screen says which one it was.
//!
//! Two kinds are never ended: programs of root, and the window managers of the sessions that logind knows.
//! logind has taken the monitors away from those already, and the whole desktop would go with them.

use rustix::{
    fs::{AtFlags, CWD, FileType, StatxFlags, statx},
    process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal},
};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    sync::{Mutex, PoisonError},
};

/// Where logind writes down its sessions.
const SESSIONS: &str = "/run/systemd/sessions";
/// The window manager of Hale, for the case that logind or the message bus do not answer.
const WINDOW_MANAGER: &str = "/usr/bin/kwin_wayland";

static ENDED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The programs that were ended so far, by their place on the disk.
pub fn ended() -> Vec<String> {
    ENDED.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Process {
    pid: i32,
    /// Whose it is; 0 as soon as anything about it is root's.
    uid: u32,
}

impl Process {
    fn of(pid: i32) -> Option<Self> {
        let status = fs::read(format!("/proc/{pid}/status")).ok()?;
        let ids = status.split(|b| *b == b'\n').find_map(|l| l.strip_prefix(b"Uid:"))?;
        let ids = std::str::from_utf8(ids).ok()?.split_ascii_whitespace().map(|n| n.parse::<u32>().ok());
        let ids = ids.collect::<Option<Vec<_>>>()?;
        Some(Self { pid, uid: if ids.contains(&0) { 0 } else { *ids.get(1)? } })
    }

    /// The program it runs.
    fn program(&self) -> String {
        let link = fs::read_link(format!("/proc/{}/exe", self.pid));
        link.map_or_else(|_| format!("({})", self.pid), |p| p.to_string_lossy().into_owned())
    }

    /// Whether it has this device open. A file on a network that does not answer must not stop us.
    fn has_open(&self, (major, minor): (u32, u32)) -> bool {
        let all = fs::read_dir(format!("/proc/{}/fd", self.pid)).into_iter().flatten().flatten();
        all.into_iter().any(|e| {
            statx(CWD, e.path(), AtFlags::STATX_DONT_SYNC, StatxFlags::TYPE).is_ok_and(|s| {
                FileType::from_raw_mode(s.stx_mode.into()) == FileType::CharacterDevice
                    && (s.stx_rdev_major, s.stx_rdev_minor) == (major, minor)
            })
        })
    }

    fn end(self) {
        let Some(fd) = Pid::from_raw(self.pid).and_then(|p| pidfd_open(p, PidfdFlags::empty()).ok()) else { return };
        // The number may have gone to another program in the meantime; from here on it cannot.
        if Self::of(self.pid) != Some(self) {
            return;
        }
        let program = self.program();
        eprintln!("{program} of {} keeps the monitors ({}) and is ended", self.uid, self.pid);
        if let Err(e) = pidfd_send_signal(&fd, Signal::KILL) {
            return eprintln!("it cannot be ended: {e}");
        }
        let mut ended = ENDED.lock().unwrap_or_else(PoisonError::into_inner);
        if !ended.contains(&program) {
            ended.push(program);
        }
    }
}

/// Ends whoever holds the monitors of this display device: [`Setup::evict`](hale_ui::kms::Setup::evict).
pub fn end(card: &Path) {
    let first = ended().is_empty();
    let owners = if first { owners(card).and_then(alive) } else { None };
    // When it is not clear who it is, or the owner is gone and somebody else goes on with what it opened:
    // everybody who has the device open.
    let guilty = owners.unwrap_or_else(|| everybody(card));
    let guilty: Vec<_> = guilty.into_iter().filter(|p| p.uid != 0).collect();
    if guilty.is_empty() {
        return;
    }
    let (managers, sure) = window_managers();
    let spared = |p: &Process| managers.contains(&p.pid) || (!sure && p.program() == WINDOW_MANAGER);
    guilty.into_iter().filter(|p| !spared(p)).for_each(Process::end);
}

/// The owner of the monitors as the kernel tells it: number and account.
fn owners(card: &Path) -> Option<Vec<Process>> {
    let number = card.file_name()?.to_str()?.strip_prefix("card")?.parse::<u32>().ok()?;
    parse(&fs::read(format!("/sys/kernel/debug/dri/{number}/clients")).ok()?)
}

/// Those of them that still run, or nothing when one of them does not.
fn alive(owners: Vec<Process>) -> Option<Vec<Process>> {
    owners.into_iter().map(|o| Process::of(o.pid).filter(|p| p.uid == o.uid || p.uid == 0)).collect()
}

/// Reads the kernel's table of those who have the device open. Its first column is a name that programs give
/// to themselves, so it may contain anything: one line that is not clear, and nothing of it counts.
fn parse(table: &[u8]) -> Option<Vec<Process>> {
    const NAME: usize = 20;
    let mut owners = Vec::new();
    for line in table.split(|b| *b == b'\n').skip(1).filter(|l| !l.is_empty()) {
        let rest = std::str::from_utf8(line.get(NAME..)?).ok()?;
        let mut words = rest.strip_prefix(' ')?.split_ascii_whitespace();
        let number = |words: &mut std::str::SplitAsciiWhitespace<'_>| words.next()?.parse::<u32>().ok();
        let yes = |word: Option<&str>| match word? {
            "y" => Some(true),
            "n" => Some(false),
            _ => None,
        };
        let pid = number(&mut words)?;
        number(&mut words)?;
        let (owner, _) = (yes(words.next())?, yes(words.next())?);
        let uid = number(&mut words)?;
        if owner {
            owners.push(Process { pid: i32::try_from(pid).ok()?, uid });
        }
    }
    Some(owners)
}

fn everybody(card: &Path) -> Vec<Process> {
    let Ok(device) = statx(CWD, card, AtFlags::empty(), StatxFlags::TYPE) else { return Vec::new() };
    let device = (device.stx_rdev_major, device.stx_rdev_minor);
    let all = fs::read_dir("/proc").into_iter().flatten().flatten();
    let all = all.filter_map(|e| Process::of(e.file_name().to_str()?.parse().ok()?));
    all.filter(|p| p.uid != 0 && p.has_open(device)).collect()
}

/// The programs that control the sessions at this computer's own monitors, and whether all of them were found.
fn window_managers() -> (Vec<i32>, bool) {
    let files = fs::read_dir(SESSIONS).into_iter().flatten().flatten();
    let names: Vec<_> = files.filter_map(|f| controller(&fs::read_to_string(f.path()).ok()?)).collect();
    let all: Vec<_> = names.iter().filter_map(|n| process_behind(n)).collect();
    let sure = all.len() == names.len();
    (all, sure)
}

/// The name on the message bus of the program that controls a session at the monitors.
fn controller(session: &str) -> Option<String> {
    let value = |key: &str| session.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='));
    let here = value("SEAT")? == "seat0" && value("VTNR")?.parse::<u16>().ok()? > 0;
    let name = value("CONTROLLER").filter(|_| here)?;
    let sane = name.starts_with(':') && name[1..].chars().all(|c| c.is_ascii_digit() || c == '.');
    sane.then(|| name.to_owned())
}

fn process_behind(name: &str) -> Option<i32> {
    let bus = "org.freedesktop.DBus";
    let answer = Command::new("/usr/bin/busctl")
        .args(["--system", "--timeout=1", "call", bus, "/org/freedesktop/DBus", bus])
        .args(["GetConnectionUnixProcessID", "s", name])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    std::str::from_utf8(&answer.stdout).ok()?.trim().strip_prefix("u ")?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "             command  tgid dev master a   uid      magic                                                             name                   id\n";

    fn table(lines: &[(&str, &str)]) -> Vec<u8> {
        let line = |(name, rest): &(&str, &str)| format!("{name:>20} {rest}\n");
        (HEAD.to_owned() + &lines.iter().map(line).collect::<String>()).into_bytes()
    }

    #[test]
    fn the_owner_is_the_one_with_the_mark() {
        let all = table(&[
            (
                "systemd-logind",
                "  612   0   n    y     0          0                                                          <unset>                   12",
            ),
            (
                "kwin_wayland",
                " 1290   0   n    n  1000          3                                                          <unset>                   14",
            ),
            (
                "not me  1 0 y y",
                "20444   0   y    y  1000          0                                                          <unset>                   31",
            ),
        ]);
        assert_eq!(parse(&all), Some(vec![Process { pid: 20444, uid: 1000 }]));
        assert_eq!(parse(HEAD.as_bytes()), Some(Vec::new()));
    }

    #[test]
    fn a_name_cannot_put_the_blame_on_somebody_else() {
        // Fifteen letters of its choice are all a program has, and a new line may be one of them.
        for name in ["a\nb", "\n  1 0   y    y", "x\n              ", "\u{fffd}\n12345678901"] {
            let all = table(&[(name, " 1290   0   y    y  1000          0  <unset>  1")]);
            assert_eq!(parse(&all), None, "{name:?}");
        }
        assert_eq!(parse(&table(&[("short", "")])), None);
    }

    #[test]
    fn only_sessions_at_the_monitors_have_a_window_manager() {
        let session = "# private\nUID=1000\nACTIVE=1\nSEAT=seat0\nCLASS=user\nVTNR=2\nCONTROLLER=:1.42\n";
        assert_eq!(controller(session).as_deref(), Some(":1.42"));
        for other in [
            session.replace("SEAT=seat0\n", ""),
            session.replace("VTNR=2", "VTNR=0"),
            session.replace("CONTROLLER=:1.42\n", ""),
            session.replace(":1.42", "--help"),
        ] {
            assert_eq!(controller(&other), None, "{other}");
        }
    }

    #[test]
    fn processes_are_known_by_what_they_have_open() {
        let me = std::process::id() as i32;
        let myself = Process::of(me).unwrap();
        // SAFETY: only reads a number.
        assert_eq!(myself.uid, unsafe { libc::geteuid() });
        let null = statx(CWD, "/dev/null", AtFlags::empty(), StatxFlags::TYPE).unwrap();
        let _open = fs::File::open("/dev/null").unwrap();
        assert!(myself.has_open((null.stx_rdev_major, null.stx_rdev_minor)));
        assert!(!myself.has_open((226, 200)));
        assert!(Process::of(i32::MAX).is_none());
    }
}
