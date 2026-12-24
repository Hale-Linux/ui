//! The part that stays. It tells polkit that it answers for this session, puts the questions in a row
//! and opens a window for one after the other. It never sees a password.

use crate::{
    bus::{BUS, Bus, Kind, Message, Value},
    order::{Order, Outcome, Waiting},
};
use hale_ui::Lang;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{
    collections::VecDeque,
    ffi::OsString,
    io::{self, Read, Write},
    os::fd::AsFd,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};

/// The service that decides.
const POLKIT: &str = "org.freedesktop.PolicyKit1";
const AUTHORITY: &str = "/org/freedesktop/PolicyKit1/Authority";
const AGENT: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";
/// Where polkit finds us.
pub const PATH: &str = "/org/halelinux/AuthenticationAgent";
/// More questions than this do not wait; nobody would ever get to them.
const LONGEST_ROW: usize = 16;
/// A window that was told to go has this long to go by itself.
const FAREWELL: Duration = Duration::from_millis(1500);

/// How the agent works; everything a test wants to be different.
pub struct Setup {
    /// The address of the system bus; empty for the usual one.
    pub bus: String,
    /// The program that shows the window, and its arguments.
    pub window: Vec<OsString>,
    /// The session; `None` asks logind for the desktop of this person.
    pub session: Option<String>,
    /// The language as polkit wants it, such as `tr_TR.UTF-8`.
    pub locale: String,
}

/// The locale for the sentences of polkit, which stand beside those of the window: the one of the session, unless
/// that has another language. polkit wants one that the system has, and the `tr` of `LANGUAGE` is none.
pub fn locale(window: Lang, session: Option<String>) -> String {
    let fits = session.filter(|name| Lang::from_locale(name) == window);
    fits.unwrap_or_else(|| match window {
        Lang::Tr => "tr_TR.UTF-8".into(),
        Lang::En => "en_US.UTF-8".into(),
    })
}

struct Question {
    call: Message,
    order: Order,
}

/// A window on the screen.
struct Window {
    question: Question,
    child: Child,
    input: Option<ChildStdin>,
    output: ChildStdout,
    said: Vec<u8>,
    answered: bool,
    leave_by: Option<Instant>,
}

/// The agent.
pub struct Agent {
    bus: Bus,
    setup: Setup,
    /// The unique name of polkit. Only this one may ask us.
    polkit: Option<String>,
    /// When to try again to tell polkit about us, and how long to wait after that.
    again: Option<(Instant, Duration)>,
    row: VecDeque<Question>,
    window: Option<Window>,
}

/// Runs until the connection to the bus is gone.
pub fn run(setup: Setup) -> io::Result<()> {
    let bus = if setup.bus.is_empty() { Bus::system()? } else { Bus::open(&setup.bus)? };
    let mut agent = Agent { bus, setup, polkit: None, again: None, row: VecDeque::new(), window: None };
    let rule = format!(
        "type='signal',sender='{BUS}',interface='{BUS}',member='NameOwnerChanged',path='/org/freedesktop/DBus',\
         arg0='{POLKIT}'"
    );
    agent.bus.ask_bus("AddMatch", vec![Value::str(rule)])?;
    agent.register(Duration::from_secs(1));
    loop {
        while let Some(message) = agent.bus.take()? {
            agent.hear(&message)?;
        }
        agent.look_after_window()?;
        agent.show_next()?;
        if agent.again.is_some_and(|(at, _)| Instant::now() >= at) {
            let wait = agent.again.map_or(Duration::ZERO, |(_, wait)| wait);
            agent.register(wait.saturating_mul(2).min(Duration::from_secs(60)));
            continue;
        }
        agent.wait()?;
    }
}

impl Agent {
    /// Tells polkit that we answer for this session. If that does not work, it is tried again after `wait`.
    fn register(&mut self, wait: Duration) {
        match self.try_register() {
            Ok((polkit, session)) => {
                println!("answers polkit in session {session}");
                self.polkit = Some(polkit);
                self.again = None;
            }
            Err(e) => {
                eprintln!("polkit does not take us, next try in {} s: {e}", wait.as_secs());
                self.again = Some((Instant::now() + wait, wait));
            }
        }
    }

    fn try_register(&mut self) -> io::Result<(String, String)> {
        let session = match &self.setup.session {
            Some(s) => s.clone(),
            None => self.session()?,
        };
        let subject = Value::Struct(vec![
            Value::str("unix-session"),
            Value::dictionary([("session-id", Value::str(session.clone()))]),
        ]);
        let body = vec![subject, Value::str(self.setup.locale.clone()), Value::str(PATH)];
        let call = Message::call(POLKIT, AUTHORITY, "org.freedesktop.PolicyKit1.Authority", REGISTER, body);
        let answer = self.bus.ask(&call)?;
        let polkit = answer.sender.ok_or_else(|| io::Error::other("the answer of polkit has no sender"))?;
        Ok((polkit, session))
    }

    /// The session with the desktop of this person. We run beside it, as a service.
    fn session(&mut self) -> io::Result<String> {
        const LOGIND: &str = "org.freedesktop.login1";
        let uid = Value::U32(rustix::process::getuid().as_raw());
        let manager = "org.freedesktop.login1.Manager";
        let user = self.bus.ask(&Message::call(LOGIND, "/org/freedesktop/login1", manager, "GetUser", vec![uid]))?;
        let path = user.text(0).unwrap_or_default().to_owned();
        let wanted = vec![Value::str("org.freedesktop.login1.User"), Value::str("Display")];
        let got = self.bus.ask(&Message::call(LOGIND, &path, "org.freedesktop.DBus.Properties", "Get", wanted))?;
        let id = got.body.first().and_then(|v| v.list().first()?.text()).unwrap_or_default();
        if id.is_empty() { Err(io::Error::other("there is no session with a desktop yet")) } else { Ok(id.to_owned()) }
    }

    fn hear(&mut self, m: &Message) -> io::Result<()> {
        match m.kind {
            Kind::Signal if m.sender.as_deref() == Some(BUS) && m.is(BUS, "NameOwnerChanged") => {
                if m.text(0) == Some(POLKIT) {
                    self.polkit_moved(m.text(2).unwrap_or_default())?;
                }
                Ok(())
            }
            Kind::Call => self.called(m),
            _ => Ok(()),
        }
    }

    /// polkit ended or began. Its questions are gone with it, and the new one does not know us.
    fn polkit_moved(&mut self, now: &str) -> io::Result<()> {
        if self.polkit.as_deref() == Some(now) {
            return Ok(());
        }
        self.polkit = None;
        self.row.clear();
        self.close_window();
        if !now.is_empty() {
            self.register(Duration::from_secs(1));
        }
        Ok(())
    }

    fn called(&mut self, m: &Message) -> io::Result<()> {
        let answer = if m.is(AGENT, "BeginAuthentication") || m.is(AGENT, "CancelAuthentication") {
            if m.sender.is_none() || m.sender != self.polkit {
                m.refuse("org.freedesktop.DBus.Error.AccessDenied", "Only polkit may ask")
            } else if m.is(AGENT, "BeginAuthentication") {
                match understand(m) {
                    // Answered when the person has decided.
                    Some(order) if self.row.len() < LONGEST_ROW => {
                        self.row.push_back(Question { call: m.clone(), order });
                        return self.tell_waiting();
                    }
                    Some(_) => m.refuse(FAILED, "Too many questions are waiting"),
                    None => m.refuse("org.freedesktop.DBus.Error.InvalidArgs", "The question is not understood"),
                }
            } else {
                self.cancel(m.text(0).unwrap_or_default())?;
                m.answer(vec![])
            }
        } else if m.is("org.freedesktop.DBus.Peer", "Ping") {
            m.answer(vec![])
        } else if m.is("org.freedesktop.DBus.Introspectable", "Introspect") {
            m.answer(vec![Value::str(INTERFACE)])
        } else {
            m.refuse("org.freedesktop.DBus.Error.UnknownMethod", "There is no such method")
        };
        self.reply(m, &answer)
    }

    fn reply(&mut self, to: &Message, answer: &Message) -> io::Result<()> {
        if !to.silent {
            self.bus.send(answer)?;
        }
        Ok(())
    }

    /// polkit does not want to know any more, because the program that asked is gone.
    fn cancel(&mut self, cookie: &str) -> io::Result<()> {
        if let Some(at) = self.row.iter().position(|q| q.order.cookie == cookie) {
            if let Some(q) = self.row.remove(at) {
                self.reply(&q.call, &q.call.refuse(CANCELLED, "The question was taken back"))?;
            }
            return self.tell_waiting();
        }
        if self.window.as_ref().is_some_and(|w| w.question.order.cookie == cookie) {
            self.answer(Outcome::Refused)?;
            self.close_window();
        }
        Ok(())
    }

    /// Tells polkit how it went, once.
    fn answer(&mut self, outcome: Outcome) -> io::Result<()> {
        let Some(w) = self.window.as_mut().filter(|w| !w.answered) else { return Ok(()) };
        w.answered = true;
        let call = w.question.call.clone();
        let answer = match outcome {
            Outcome::Granted => call.answer(vec![]),
            Outcome::Refused => call.refuse(CANCELLED, "The person said no"),
            Outcome::Failed => call.refuse(FAILED, "The person could not be asked"),
        };
        println!("{}: {}", w.question.order.action, outcome.word());
        self.reply(&call, &answer)
    }

    /// Closes the window's input; that tells it to go.
    fn close_window(&mut self) {
        if let Some(w) = &mut self.window {
            w.answered = true;
            w.input = None;
            w.leave_by.get_or_insert(Instant::now() + FAREWELL);
        }
    }

    fn show_next(&mut self) -> io::Result<()> {
        if self.window.is_some() {
            return Ok(());
        }
        let Some(mut question) = self.row.pop_front() else { return Ok(()) };
        question.order.waiting = self.row.len();
        match open(&self.setup.window, &question.order) {
            Ok((child, input, output)) => {
                self.window = Some(Window {
                    question,
                    child,
                    input: Some(input),
                    output,
                    said: Vec::new(),
                    answered: false,
                    leave_by: None,
                });
                Ok(())
            }
            Err(e) => {
                eprintln!("the window cannot be opened: {e}");
                let answer = question.call.refuse(FAILED, "The person could not be asked");
                self.reply(&question.call, &answer)
            }
        }
    }

    fn tell_waiting(&mut self) -> io::Result<()> {
        let waiting = self.row.len();
        if let Some(input) = self.window.as_mut().and_then(|w| w.input.as_mut()) {
            // A window that is just closing does not read any more.
            let _ = writeln!(input, "{}", serde_json::to_string(&Waiting { waiting })?);
        }
        Ok(())
    }

    /// Reads what the window has decided, and sees whether it has gone.
    fn look_after_window(&mut self) -> io::Result<()> {
        let Some(w) = &mut self.window else { return Ok(()) };
        if w.leave_by.is_some_and(|at| Instant::now() >= at) {
            let _ = w.child.kill();
        }
        let mut gone = false;
        while !gone && is_ready(&w.output, Duration::ZERO)? {
            let mut part = [0; 64];
            match w.output.read(&mut part) {
                Ok(0) | Err(_) => gone = true,
                Ok(n) => w.said.extend_from_slice(&part[..n]),
            }
        }
        let word =
            w.said.iter().position(|b| *b == b'\n').map(|end| String::from_utf8_lossy(&w.said[..end]).into_owned());
        if gone || word.is_some() {
            self.answer(Outcome::from_word(word.as_deref().unwrap_or_default()))?;
        }
        if gone && let Some(mut w) = self.window.take() {
            let _ = w.child.wait();
        }
        Ok(())
    }

    /// Sleeps until the bus or the window has something to say.
    fn wait(&self) -> io::Result<()> {
        let next = [self.again.map(|(at, _)| at), self.window.as_ref().and_then(|w| w.leave_by)];
        let left = next.into_iter().flatten().min().map(|at| at.saturating_duration_since(Instant::now()));
        let mut fds = vec![PollFd::from_borrowed_fd(self.bus.fd(), PollFlags::IN)];
        fds.extend(self.window.iter().map(|w| PollFd::from_borrowed_fd(w.output.as_fd(), PollFlags::IN)));
        match poll(&mut fds, left.map(time).as_ref()) {
            Ok(_) | Err(rustix::io::Errno::INTR) => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

const REGISTER: &str = "RegisterAuthenticationAgent";
const CANCELLED: &str = "org.freedesktop.PolicyKit1.Error.Cancelled";
const FAILED: &str = "org.freedesktop.PolicyKit1.Error.Failed";
const INTERFACE: &str = r#"<!DOCTYPE node PUBLIC "-//freedesktop//DTD D-BUS Object Introspection 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd">
<node>
 <interface name="org.freedesktop.PolicyKit1.AuthenticationAgent">
  <method name="BeginAuthentication">
   <arg type="s" name="action_id" direction="in"/>
   <arg type="s" name="message" direction="in"/>
   <arg type="s" name="icon_name" direction="in"/>
   <arg type="a{ss}" name="details" direction="in"/>
   <arg type="s" name="cookie" direction="in"/>
   <arg type="a(sa{sv})" name="identities" direction="in"/>
  </method>
  <method name="CancelAuthentication">
   <arg type="s" name="cookie" direction="in"/>
  </method>
 </interface>
</node>
"#;

fn time(d: Duration) -> Timespec {
    // One millisecond more, so that the time has really come after it.
    let d = d + Duration::from_millis(1);
    Timespec { tv_sec: d.as_secs() as i64, tv_nsec: d.subsec_nanos().into() }
}

fn is_ready(fd: &impl AsFd, wait: Duration) -> io::Result<bool> {
    let mut fds = [PollFd::new(fd, PollFlags::IN)];
    let time = Timespec { tv_sec: wait.as_secs() as i64, tv_nsec: wait.subsec_nanos().into() };
    match poll(&mut fds, Some(&time)) {
        Ok(n) => Ok(n > 0),
        Err(rustix::io::Errno::INTR) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn open(command: &[OsString], order: &Order) -> io::Result<(Child, ChildStdin, ChildStdout)> {
    let [program, args @ ..] = command else { return Err(io::ErrorKind::InvalidInput.into()) };
    let mut child = Command::new(program).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(io::Error::other("the window has no pipes"));
    };
    writeln!(input, "{}", serde_json::to_string(order)?)?;
    Ok((child, input, output))
}

/// Takes the call of polkit apart: `sssa{ss}sa(sa{sv})`.
fn understand(m: &Message) -> Option<Order> {
    let [action, message, _icon, details, cookie, identities] = m.body.as_slice() else { return None };
    let of = |v: &Value| v.text().map(str::to_owned);
    let people = identities.list().iter().filter_map(|identity| {
        let [kind, about] = identity.list() else { return None };
        (kind.text()? == "unix-user").then(|| about.entries().find(|(name, _)| *name == "uid")?.1.number())?
    });
    Some(Order {
        action: of(action)?,
        message: of(message)?,
        details: details.entries().filter_map(|(name, value)| Some((name.to_owned(), of(value)?))).collect(),
        cookie: of(cookie)?,
        people: people.collect(),
        waiting: 0,
    })
}
