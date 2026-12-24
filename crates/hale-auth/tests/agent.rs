//! The agent between a made-up polkit and a made-up window.

use hale_auth::{
    agent::{self, PATH, Setup},
    bus::{BUS, Bus, Kind, Message, Value},
    order::Order,
};
use hale_ui::Lang;
use std::{
    fs,
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

const POLKIT: &str = "org.freedesktop.PolicyKit1";
const AGENT: &str = "org.freedesktop.PolicyKit1.AuthenticationAgent";

/// Does what the name of the action says, and writes down everything it was told.
const WINDOW: &str = r#"
read -r order; printf '%s\n' "$order" >> "$0"
case $order in
  *test.yes*) echo granted ;;
  *test.no*) echo refused ;;
  *test.fall*) kill -9 $$ ;;
  *test.wait*) while read -r more; do printf '%s\n' "$more" >> "$0"; done; echo closed >> "$0" ;;
esac
"#;

/// The bus and polkit in one.
struct World {
    bus: Bus,
    listener: UnixListener,
    told: PathBuf,
    folder: PathBuf,
}

impl World {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("hale-auth-agent-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let (socket, told) = (folder.join("bus"), folder.join("told"));
        fs::write(&told, "").unwrap();
        let listener = UnixListener::bind(&socket).unwrap();
        let setup = Setup {
            bus: format!("unix:path={}", socket.display()),
            window: vec!["/bin/sh".into(), "-c".into(), WINDOW.into(), told.clone().into()],
            session: Some("3".into()),
            locale: "tr_TR.UTF-8".into(),
        };
        thread::spawn(move || agent::run(setup));
        let bus = Bus::over(greet(listener.accept().unwrap().0));
        let mut world = Self { bus, listener, told, folder };
        let hello = world.expect("Hello");
        world.reply(&hello, BUS, vec![Value::str(":1.9")]);
        let rule = world.expect("AddMatch");
        assert!(rule.text(0).unwrap().contains(POLKIT));
        world.reply(&rule, BUS, vec![]);
        world.registers(":1.7");
        world
    }

    fn registers(&mut self, polkit: &str) {
        let call = self.expect("RegisterAuthenticationAgent");
        let signature: String = call.body.iter().map(Value::signature).collect();
        assert_eq!(signature, "(sa{sv})ss");
        let [kind, about] = call.body[0].list() else { panic!("{:?}", call.body) };
        assert_eq!(kind.text(), Some("unix-session"));
        assert_eq!(about.entries().next().and_then(|(n, v)| Some((n, v.text()?))), Some(("session-id", "3")));
        assert_eq!((call.text(1), call.text(2)), (Some("tr_TR.UTF-8"), Some(PATH)));
        self.reply(&call, polkit, vec![]);
    }

    fn next(&mut self) -> Message {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            if let Some(m) = self.bus.take().unwrap() {
                return m;
            }
            thread::sleep(Duration::from_millis(5));
        }
        panic!("the agent said nothing; the window was told {}", self.told())
    }

    fn expect(&mut self, member: &str) -> Message {
        let m = self.next();
        assert_eq!((m.kind, m.member.as_deref()), (Kind::Call, Some(member)), "{m:?}");
        m
    }

    fn reply(&mut self, to: &Message, from: &str, body: Vec<Value>) {
        let mut m = to.answer(body);
        m.sender = Some(from.into());
        self.bus.send(&m).unwrap();
    }

    /// polkit asks; returns the number of the call.
    fn begin(&mut self, from: &str, action: &str, cookie: &str) -> u32 {
        let details = Value::Array(
            "{ss}".into(),
            vec![Value::Entry(Box::new((Value::str("polkit.subject-pid"), Value::str("4242"))))],
        );
        let who = Value::Struct(vec![Value::str("unix-user"), Value::dictionary([("uid", Value::U32(1000))])]);
        let body = vec![
            Value::str(action),
            Value::str("A sentence of polkit"),
            Value::str(""),
            details,
            Value::str(cookie),
            Value::Array("(sa{sv})".into(), vec![who]),
        ];
        self.call(from, "BeginAuthentication", body)
    }

    fn call(&mut self, from: &str, member: &str, body: Vec<Value>) -> u32 {
        let mut m = Message::call(":1.9", PATH, AGENT, member, body);
        m.sender = Some(from.into());
        self.bus.send(&m).unwrap()
    }

    /// The agent's answer to a call: `None` when it is granted, else the name of the error.
    fn answer(&mut self, call: u32) -> Option<String> {
        let m = self.next();
        assert_eq!(m.reply_to, Some(call), "{m:?}");
        (m.kind == Kind::Error).then(|| m.error.unwrap_or_default())
    }

    fn told(&self) -> String {
        fs::read_to_string(&self.told).unwrap_or_default()
    }

    fn until_told(&self, text: &str) {
        let end = Instant::now() + Duration::from_secs(10);
        while !self.told().contains(text) {
            assert!(Instant::now() < end, "never told {text:?}, only {}", self.told());
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn greet(mut stream: UnixStream) -> UnixStream {
    assert!(line(&mut stream).starts_with("\0AUTH EXTERNAL "));
    stream.write_all(b"OK 0123456789abcdef0123456789abcdef\r\n").unwrap();
    assert_eq!(line(&mut stream), "BEGIN\r\n");
    stream
}

/// One line and nothing of what follows.
fn line(stream: &mut UnixStream) -> String {
    let mut line = Vec::new();
    while !line.ends_with(b"\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        line.push(byte[0]);
    }
    String::from_utf8(line).unwrap()
}

const CANCELLED: &str = "org.freedesktop.PolicyKit1.Error.Cancelled";
const FAILED: &str = "org.freedesktop.PolicyKit1.Error.Failed";

#[test]
fn polkit_uses_the_language_of_the_window() {
    let locale = |window, session: &str| agent::locale(window, Some(session.to_owned()).filter(|s| !s.is_empty()));
    assert_eq!(locale(Lang::Tr, "tr_TR.UTF-8"), "tr_TR.UTF-8");
    // Somebody chose another language in the settings of the desktop, which leave the locale alone.
    assert_eq!(locale(Lang::Tr, "en_US.UTF-8"), "tr_TR.UTF-8");
    assert_eq!(locale(Lang::En, "tr_TR.UTF-8"), "en_US.UTF-8");
    // The window has no German, but polkit has.
    assert_eq!(locale(Lang::En, "de_DE.UTF-8"), "de_DE.UTF-8");
    assert_eq!(locale(Lang::En, ""), "en_US.UTF-8");
}

#[test]
fn polkit_gets_the_answer_of_the_window() {
    let mut w = World::new("answers");
    let yes = w.begin(":1.7", "org.test.yes", "1-a");
    assert_eq!(w.answer(yes), None);
    let order: Order = serde_json::from_str(w.told().lines().next().unwrap()).unwrap();
    assert_eq!((order.action.as_str(), order.cookie.as_str(), &order.people[..]), ("org.test.yes", "1-a", &[1000][..]));
    assert_eq!((order.asking(), order.message.as_str()), (Some(4242), "A sentence of polkit"));
    let no = w.begin(":1.7", "org.test.no", "2-a");
    assert_eq!(w.answer(no).as_deref(), Some(CANCELLED));
}

#[test]
fn a_window_that_falls_grants_nothing() {
    let mut w = World::new("falls");
    let fall = w.begin(":1.7", "org.test.fall", "1-a");
    assert_eq!(w.answer(fall).as_deref(), Some(FAILED));
    let yes = w.begin(":1.7", "org.test.yes", "2-a");
    assert_eq!(w.answer(yes), None, "the next one gets a window again");
}

#[test]
fn two_questions_come_one_after_the_other() {
    let mut w = World::new("two");
    let first = w.begin(":1.7", "org.test.wait", "1-a");
    w.until_told("org.test.wait");
    let second = w.begin(":1.7", "org.test.yes", "2-a");
    w.until_told(r#"{"waiting":1}"#);
    assert!(!w.told().contains("org.test.yes"), "two windows at once");
    let cancel = w.call(":1.7", "CancelAuthentication", vec![Value::str("1-a")]);
    assert_eq!(w.answer(first).as_deref(), Some(CANCELLED));
    assert_eq!(w.answer(cancel), None);
    assert_eq!(w.answer(second), None);
    assert!(w.told().contains("closed"), "the window was not told that nobody wants to know");
}

#[test]
fn a_waiting_question_can_be_taken_back() {
    let mut w = World::new("back");
    let first = w.begin(":1.7", "org.test.wait", "1-a");
    w.until_told("org.test.wait");
    let second = w.begin(":1.7", "org.test.yes", "2-a");
    w.until_told(r#"{"waiting":1}"#);
    let cancel = w.call(":1.7", "CancelAuthentication", vec![Value::str("2-a")]);
    assert_eq!(w.answer(second).as_deref(), Some(CANCELLED));
    assert_eq!(w.answer(cancel), None);
    w.until_told(r#"{"waiting":0}"#);
    assert!(!w.told().contains("org.test.yes"));
    let cancel = w.call(":1.7", "CancelAuthentication", vec![Value::str("1-a")]);
    assert_eq!(w.answer(first).as_deref(), Some(CANCELLED));
    assert_eq!(w.answer(cancel), None);
}

#[test]
fn nobody_but_polkit_can_open_the_window() {
    let mut w = World::new("strangers");
    let call = w.begin(":1.66", "org.test.yes", "1-a");
    assert_eq!(w.answer(call).as_deref(), Some("org.freedesktop.DBus.Error.AccessDenied"));
    assert_eq!(w.told(), "");
    let call = w.call(":1.7", "BeginAuthentication", vec![Value::str("only this")]);
    assert_eq!(w.answer(call).as_deref(), Some("org.freedesktop.DBus.Error.InvalidArgs"));
}

#[test]
fn a_new_polkit_gets_to_know_us() {
    let mut w = World::new("restart");
    let first = w.begin(":1.7", "org.test.wait", "1-a");
    w.until_told("org.test.wait");
    let changed = |new: &str, old: &str| {
        let body = [POLKIT, old, new].map(Value::str).into();
        let mut m = Message::signal("/org/freedesktop/DBus", BUS, "NameOwnerChanged", body);
        m.sender = Some(BUS.into());
        m
    };
    w.bus.send(&changed("", ":1.7")).unwrap();
    w.until_told("closed");
    w.bus.send(&changed(":1.8", "")).unwrap();
    w.registers(":1.8");
    let old = w.begin(":1.7", "org.test.yes", "2-a");
    assert_eq!(w.answer(old).as_deref(), Some("org.freedesktop.DBus.Error.AccessDenied"));
    let new = w.begin(":1.8", "org.test.yes", "3-a");
    assert_eq!(w.answer(new), None);
    let _ = (first, &w.listener);
}
