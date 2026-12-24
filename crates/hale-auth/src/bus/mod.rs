//! A small client for D-Bus, in place of a library with an engine of its own: this program rests for
//! weeks and answers a handful of calls.

mod value;

use std::{
    collections::VecDeque,
    io::{self, BufRead, BufReader, Read, Write},
    os::{
        fd::{AsFd, BorrowedFd},
        linux::net::SocketAddrExt,
        unix::net::{SocketAddr, UnixStream},
    },
    time::Duration,
};

pub use value::{Reader, Value, Writer};

/// The longest message we read. The specification allows more, but nobody has to send us such a thing.
const LONGEST: usize = 1 << 20;
/// How long an answer to one of our calls may take.
const PATIENCE: Duration = Duration::from_secs(25);

/// What kind of message it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Somebody calls a method.
    Call = 1,
    /// The answer to a call.
    Return = 2,
    /// The call did not work.
    Error = 3,
    /// Something happened.
    Signal = 4,
}

/// A message.
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// What kind it is.
    pub kind: Kind,
    /// Its number, given by the sender.
    pub serial: u32,
    /// Nobody waits for an answer.
    pub silent: bool,
    /// The object.
    pub path: Option<String>,
    /// The interface.
    pub interface: Option<String>,
    /// Name of the method or signal.
    pub member: Option<String>,
    /// Name of the error.
    pub error: Option<String>,
    /// The number of the call it answers.
    pub reply_to: Option<u32>,
    /// Who shall get it.
    pub destination: Option<String>,
    /// Who sent it; the bus vouches for this.
    pub sender: Option<String>,
    /// What it carries.
    pub body: Vec<Value>,
}

impl Message {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            serial: 0,
            silent: false,
            path: None,
            interface: None,
            member: None,
            error: None,
            reply_to: None,
            destination: None,
            sender: None,
            body: Vec::new(),
        }
    }

    /// A call of a method.
    pub fn call(to: &str, path: &str, interface: &str, member: &str, body: Vec<Value>) -> Self {
        Self {
            path: Some(path.into()),
            interface: Some(interface.into()),
            member: Some(member.into()),
            destination: Some(to.into()),
            body,
            ..Self::new(Kind::Call)
        }
    }

    /// A signal for everybody who listens.
    pub fn signal(path: &str, interface: &str, member: &str, body: Vec<Value>) -> Self {
        Self {
            path: Some(path.into()),
            interface: Some(interface.into()),
            member: Some(member.into()),
            body,
            ..Self::new(Kind::Signal)
        }
    }

    /// The answer to this call.
    pub fn answer(&self, body: Vec<Value>) -> Self {
        Self { reply_to: Some(self.serial), destination: self.sender.clone(), body, ..Self::new(Kind::Return) }
    }

    /// The answer that this call did not work.
    pub fn refuse(&self, error: &str, text: &str) -> Self {
        Self {
            error: Some(error.into()),
            reply_to: Some(self.serial),
            destination: self.sender.clone(),
            body: vec![Value::str(text)],
            ..Self::new(Kind::Error)
        }
    }

    /// Whether it is this method or signal.
    pub fn is(&self, interface: &str, member: &str) -> bool {
        // The interface of a call may be left out.
        self.interface.as_deref().is_none_or(|i| i == interface) && self.member.as_deref() == Some(member)
    }

    /// A text in the body.
    pub fn text(&self, at: usize) -> Option<&str> {
        self.body.get(at)?.text()
    }

    fn write(&self, serial: u32) -> Vec<u8> {
        let mut body = Writer::default();
        self.body.iter().for_each(|v| body.value(v));
        let signature: String = self.body.iter().map(Value::signature).collect();
        let mut fields = Vec::new();
        let mut field = |code: u8, value: Option<Value>| {
            if let Some(v) = value {
                fields.push(Value::Struct(vec![Value::Byte(code), Value::Variant(Box::new(v))]));
            }
        };
        field(1, self.path.clone().map(Value::Path));
        field(2, self.interface.clone().map(Value::Str));
        field(3, self.member.clone().map(Value::Str));
        field(4, self.error.clone().map(Value::Str));
        field(5, self.reply_to.map(Value::U32));
        field(6, self.destination.clone().map(Value::Str));
        field(7, self.sender.clone().map(Value::Str));
        field(8, (!signature.is_empty()).then_some(Value::Signature(signature)));
        let mut all = Writer(vec![b'l', self.kind as u8, u8::from(self.silent), 1]);
        all.u32(body.0.len() as u32);
        all.u32(serial);
        all.value(&Value::Array("(yv)".into(), fields));
        all.align(8);
        all.0.extend_from_slice(&body.0);
        all.0
    }

    fn read(data: &[u8]) -> io::Result<Self> {
        let big = data[0] == b'B';
        let mut head = Reader::new(data, big);
        let start = head.values("yyyyuu")?;
        let kind = match start[1] {
            Value::Byte(1) => Kind::Call,
            Value::Byte(2) => Kind::Return,
            Value::Byte(3) => Kind::Error,
            _ => Kind::Signal,
        };
        let mut m = Self::new(kind);
        m.silent = matches!(start[2], Value::Byte(f) if f & 1 != 0);
        m.serial = start[5].number().unwrap_or_default();
        let fields = head.values("a(yv)")?;
        let mut signature = String::new();
        for field in fields[0].list() {
            let [Value::Byte(code), value] = field.list() else { continue };
            let text = || value.text().map(str::to_owned);
            match code {
                1 => m.path = text(),
                2 => m.interface = text(),
                3 => m.member = text(),
                4 => m.error = text(),
                5 => m.reply_to = value.number(),
                6 => m.destination = text(),
                7 => m.sender = text(),
                8 => signature = text().unwrap_or_default(),
                _ => {}
            }
        }
        head.align(8)?;
        m.body = Reader::new(&data[head.position()..], big).values(&signature)?;
        Ok(m)
    }
}

/// A connection to a message bus.
pub struct Bus {
    stream: UnixStream,
    said: Vec<u8>,
    serial: u32,
    /// Messages that came while we waited for an answer.
    waiting: VecDeque<Message>,
    /// The name the bus gave us.
    pub name: String,
}

impl Bus {
    /// The bus of the system.
    pub fn system() -> io::Result<Self> {
        let address = std::env::var("DBUS_SYSTEM_BUS_ADDRESS").unwrap_or_default();
        Self::open(if address.is_empty() { "unix:path=/run/dbus/system_bus_socket" } else { &address })
    }

    /// Connects to the first address that works; several are separated by semicolons.
    pub fn open(addresses: &str) -> io::Result<Self> {
        let mut last = io::Error::new(io::ErrorKind::InvalidInput, "no address of a message bus is known");
        for address in addresses.split(';') {
            match connect(address).and_then(Self::greet) {
                Ok(bus) => return Ok(bus),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn greet(mut stream: UnixStream) -> io::Result<Self> {
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.set_write_timeout(Some(PATIENCE))?;
        let uid = rustix::process::getuid().as_raw().to_string();
        let hex: String = uid.bytes().map(|b| format!("{b:02x}")).collect();
        write!(stream, "\0AUTH EXTERNAL {hex}\r\n")?;
        let mut line = String::new();
        // The bus says nothing more until we begin, so nothing gets lost in the reader.
        BufReader::new(&stream).read_line(&mut line)?;
        if !line.starts_with("OK ") {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "the message bus does not let us in"));
        }
        stream.write_all(b"BEGIN\r\n")?;
        let mut bus = Self::over(stream);
        bus.name = bus.ask_bus("Hello", vec![])?.text(0).unwrap_or_default().to_owned();
        Ok(bus)
    }

    /// A connection on which both sides have already begun. Tests play the bus with it.
    pub fn over(stream: UnixStream) -> Self {
        Self { stream, said: Vec::new(), serial: 0, waiting: VecDeque::new(), name: String::new() }
    }

    /// Something to wait on for the next message. Call [`take`](Self::take) until it gives nothing first.
    pub fn fd(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }

    /// Sends a message and returns its number.
    pub fn send(&mut self, message: &Message) -> io::Result<u32> {
        self.serial = self.serial.checked_add(1).unwrap_or(1);
        self.stream.write_all(&message.write(self.serial))?;
        Ok(self.serial)
    }

    /// Calls a method and waits for the answer. An error of the other side is an error here.
    pub fn ask(&mut self, message: &Message) -> io::Result<Message> {
        let serial = self.send(message)?;
        loop {
            let m = match self.parse()? {
                Some(m) => m,
                None => {
                    self.fill()?;
                    continue;
                }
            };
            if m.reply_to != Some(serial) {
                self.waiting.push_back(m);
            } else if m.kind == Kind::Error {
                let text = m.text(0).unwrap_or_default();
                return Err(io::Error::other(format!("{}: {text}", m.error.as_deref().unwrap_or_default())));
            } else {
                return Ok(m);
            }
        }
    }

    /// Calls a method of the bus itself.
    pub fn ask_bus(&mut self, member: &str, body: Vec<Value>) -> io::Result<Message> {
        self.ask(&Message::call(BUS, "/org/freedesktop/DBus", BUS, member, body))
    }

    /// The next message that is already here. `Err` when the connection is gone.
    pub fn take(&mut self) -> io::Result<Option<Message>> {
        if let Some(m) = self.waiting.pop_front() {
            return Ok(Some(m));
        }
        if let Some(m) = self.parse()? {
            return Ok(Some(m));
        }
        self.stream.set_nonblocking(true)?;
        let filled = self.fill();
        self.stream.set_nonblocking(false)?;
        match filled {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
            Ok(()) => self.parse(),
        }
    }

    fn fill(&mut self) -> io::Result<()> {
        let mut part = [0; 4096];
        match self.stream.read(&mut part)? {
            0 => Err(io::Error::new(io::ErrorKind::ConnectionAborted, "the message bus is gone")),
            n => {
                self.said.extend_from_slice(&part[..n]);
                Ok(())
            }
        }
    }

    /// Takes one whole message out of what was read.
    fn parse(&mut self) -> io::Result<Option<Message>> {
        if self.said.len() < 16 {
            return Ok(None);
        }
        let big = self.said[0] == b'B';
        let number = |at: usize| -> usize {
            let b = [0, 1, 2, 3].map(|i| self.said[at + i]);
            (if big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) }) as usize
        };
        let (body, fields) = (number(4), number(12));
        if !matches!(self.said[0], b'l' | b'B') || body > LONGEST || fields > LONGEST {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the message bus sent nonsense"));
        }
        let length = (16 + fields).next_multiple_of(8) + body;
        if self.said.len() < length {
            return Ok(None);
        }
        let message = Message::read(&self.said[..length]);
        self.said.drain(..length);
        message.map(Some)
    }
}

/// The bus itself, as a name and as an interface.
pub const BUS: &str = "org.freedesktop.DBus";

/// Opens the socket behind an address such as `unix:path=/run/dbus/system_bus_socket`.
fn connect(address: &str) -> io::Result<UnixStream> {
    let options = address.trim().strip_prefix("unix:").unwrap_or_default();
    let value = |key: &str| options.split(',').find_map(|o| o.strip_prefix(key)?.strip_prefix('=')).map(unescape);
    if let Some(path) = value("path") {
        UnixStream::connect(path)
    } else if let Some(name) = value("abstract") {
        UnixStream::connect_addr(&SocketAddr::from_abstract_name(name)?)
    } else {
        Err(io::Error::new(io::ErrorKind::Unsupported, format!("the address {address:?} is not understood")))
    }
}

/// In addresses, unusual bytes are written as `%` and two figures.
fn unescape(text: &str) -> String {
    let (mut out, bytes, mut i) = (Vec::new(), text.as_bytes(), 0);
    while i < bytes.len() {
        let hex = |s: &[u8]| std::str::from_utf8(s).ok().and_then(|s| u8::from_str_radix(s, 16).ok());
        match bytes.get(i + 1..i + 3).and_then(hex) {
            Some(b) if bytes[i] == b'%' => {
                out.push(b);
                i += 3;
            }
            _ => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_the_way() {
        let call = Message::call("org.a.B", "/org/a", "org.a.I", "Do", vec![Value::str("ş"), Value::U32(3)]);
        let data = call.write(7);
        assert!(data.len().is_multiple_of(4));
        let got = Message::read(&data).unwrap();
        assert_eq!((got.serial, got.text(0), got.body.len()), (7, Some("ş"), 2));
        assert!(got.is("org.a.I", "Do") && !got.is("org.a.J", "Do"));
        let error = got.refuse("org.a.No", "never");
        let got = Message::read(&error.write(8)).unwrap();
        assert_eq!((got.kind, got.reply_to, got.error.as_deref()), (Kind::Error, Some(7), Some("org.a.No")));
    }

    #[test]
    fn addresses_are_understood() {
        assert_eq!(unescape("/run/a%20b%2"), "/run/a b%2");
        assert!(connect("tcp:host=localhost").is_err());
        assert!(connect("unix:path=/nonexistent/bus").is_err());
    }

    #[test]
    fn a_message_in_pieces_waits_for_its_rest() {
        let (ours, theirs) = UnixStream::pair().unwrap();
        let mut bus = Bus::over(ours);
        let data = Message::signal("/a", "org.a.I", "Now", vec![Value::str("x".repeat(5000))]).write(1);
        assert_eq!(bus.take().unwrap(), None);
        (&theirs).write_all(&data[..100]).unwrap();
        assert_eq!(bus.take().unwrap(), None);
        (&theirs).write_all(&data[100..]).unwrap();
        let mut got = None;
        while got.is_none() {
            got = bus.take().unwrap();
        }
        assert_eq!(got.unwrap().member.as_deref(), Some("Now"));
        drop(theirs);
        assert!(bus.take().is_err());
    }
}
