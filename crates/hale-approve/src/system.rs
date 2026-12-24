//! The world of the screen as it really is: the clock, the password check, the system service.

use crate::{
    flow::{Msg, Outside},
    pam, rival,
    wire::{Event, LONGEST, Lines, Order, understand},
};
use hale_ui::{Secret, Sender, kms};
use std::{
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// How long to look for the system service; it may be starting at this very moment.
const LOOK: Duration = Duration::from_secs(5);

/// The real thing.
pub struct System {
    socket: PathBuf,
    haled: Arc<Mutex<Option<UnixStream>>>,
}

impl System {
    /// Will talk to the system service at `socket`.
    pub fn new(socket: PathBuf) -> Self {
        Self { socket, haled: Arc::default() }
    }
}

/// One line for the program that watches over us.
fn report(line: &str) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{line}").and_then(|()| out.flush());
}

impl Outside for System {
    fn open(&mut self, to: Sender<Msg>) {
        report(&format!("terminal {}", kms::active_terminal().unwrap_or_default()));
        let (socket, haled) = (self.socket.clone(), self.haled.clone());
        thread::spawn(move || {
            if let Err(e) = listen(&socket, &haled, &to) {
                eprintln!("the system service cannot be reached: {e}");
            }
            to.send(Msg::Lost);
        });
    }

    fn tell(&mut self, order: &Order<'_>) -> bool {
        let mut haled = self.haled.lock().unwrap_or_else(PoisonError::into_inner);
        haled.as_mut().is_some_and(|s| s.write_all(&order.line()).is_ok())
    }

    fn check(&mut self, uid: u32, password: Secret, hash: String, to: Sender<Msg>) {
        thread::spawn(move || {
            let proof = match pam::account(uid) {
                Some(user) => pam::check(&user, &password, None),
                None => pam::Proof::Broken(format!("there is no account {uid}")),
            };
            if let pam::Proof::Broken(why) = &proof {
                eprintln!("the password of {uid} cannot be checked: {why}");
            }
            drop(password);
            to.send(Msg::Checked { hash, proof });
        });
    }

    fn now(&self) -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
    }

    fn clock(&self, at: i64) -> (u8, u8) {
        let seconds = at.div_euclid(1000) as libc::time_t;
        // SAFETY: localtime_r reads one number and fills one structure, both on the stack.
        let local = unsafe {
            let mut out: libc::tm = std::mem::zeroed();
            libc::localtime_r(&seconds, &mut out);
            out
        };
        (local.tm_hour as u8, local.tm_min as u8)
    }

    fn account(&self, uid: u32) -> Option<String> {
        pam::account(uid)
    }

    fn ended(&self) -> Vec<String> {
        rival::ended()
    }

    fn alive(&mut self) {
        report("alive");
    }

    fn leaving(&mut self) {
        report("leaving");
    }
}

fn listen(socket: &PathBuf, haled: &Mutex<Option<UnixStream>>, to: &Sender<Msg>) -> io::Result<()> {
    let start = SystemTime::now();
    let mut stream = loop {
        match UnixStream::connect(socket) {
            Ok(s) => break s,
            Err(e) if start.elapsed().is_ok_and(|t| t > LOOK) => return Err(e),
            Err(_) => thread::sleep(Duration::from_millis(200)),
        }
    };
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    stream.write_all(&Order::Subscribe.line())?;
    *haled.lock().unwrap_or_else(PoisonError::into_inner) = Some(stream.try_clone()?);
    let (mut lines, mut buffer) = (Lines::new(LONGEST), vec![0; 16 << 10]);
    loop {
        let n = match stream.read(&mut buffer) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let mut events: Vec<Event> = Vec::new();
        let mut bad = None;
        lines.feed(&buffer[..n], |line| match line.map(understand) {
            Some(Ok(event)) => events.extend(event),
            Some(Err(e)) => bad = Some(e.to_string()),
            None => bad = Some("a line without end".to_owned()),
        });
        // From the first line that makes no sense on, nothing can be trusted any more.
        if let Some(why) = bad {
            return Err(io::Error::new(io::ErrorKind::InvalidData, why));
        }
        events.into_iter().for_each(|e| to.send(Msg::Heard(e)));
    }
}
