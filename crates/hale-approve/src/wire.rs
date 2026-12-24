//! The approval socket: one JSON object per line, in both directions.

use hale_ui::Words;
use serde::{Deserialize, Deserializer, Serialize};

/// Where the system service listens.
pub const SOCKET: &str = "/run/hale/approve.sock";

/// No line of the system service is longer.
pub const LONGEST: usize = 1 << 20;

/// What a person has to do to approve a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Needs {
    /// Hold a key.
    Hold,
    /// Type the password, then hold the key.
    Password,
}

/// One line of what a request means.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Row {
    /// What the line is about.
    #[serde(deserialize_with = "or_default")]
    pub label: Words,
    /// The words.
    #[serde(deserialize_with = "or_default")]
    pub text: Words,
    /// A path, a setting, a command, exactly as it is.
    pub code: Option<String>,
}

/// Whether it can be taken back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Undo {
    /// It can.
    pub possible: bool,
    /// How, or why not.
    #[serde(deserialize_with = "or_default")]
    pub text: Words,
}

/// Who wants it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Asked {
    /// The assistant or a program: its name, or only the name of its file when it is not known.
    #[serde(deserialize_with = "or_default")]
    pub who: String,
    /// Another assistant for which Memo asks. Only a word on the screen, so a value that makes no sense is
    /// as good as none.
    #[serde(deserialize_with = "or_nobody")]
    pub assistant: String,
    /// The system service made sure that the name is true. Not a word about it means no.
    #[serde(deserialize_with = "or_default")]
    pub known: bool,
    /// Where the program lies, when it is not known.
    #[serde(deserialize_with = "or_default")]
    pub path: String,
    /// The login name, when more than one person is logged in.
    #[serde(deserialize_with = "or_default")]
    pub account: String,
    /// The reason in the words of the program. Nobody has checked them.
    #[serde(deserialize_with = "or_default")]
    pub quote: String,
}

fn or_nobody<'de, D: Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    Ok(match serde_json::Value::deserialize(from)? {
        serde_json::Value::String(name) => name,
        _ => String::new(),
    })
}

/// Requests that are kept back while the session is locked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub struct Locked {
    /// Whose session it is; also whose password opens it.
    pub uid: u32,
    /// How many requests wait behind it.
    pub count: u32,
}

/// A request that waits for a person.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Pending {
    /// Its name.
    pub id: String,
    /// Stands for everything that is on the screen; goes back with the approval.
    pub hash: String,
    /// When it was made, in milliseconds since 1970.
    #[serde(default)]
    pub created: i64,
    /// From then on it cannot be approved any more.
    pub expires: i64,
    /// Whose request it is; also whose password counts.
    pub uid: u32,
    /// What will happen, in one sentence.
    pub title: Words,
    /// The details.
    #[serde(default, deserialize_with = "or_default")]
    pub rows: Vec<Row>,
    /// Whether it can be taken back.
    #[serde(default, deserialize_with = "or_default")]
    pub undo: Undo,
    /// What it takes to approve it.
    pub needs: Needs,
    /// Who wants it.
    #[serde(default, deserialize_with = "or_default")]
    pub asked: Asked,
}

/// What the system service says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// Everything that is waiting now.
    Pending(Vec<Pending>),
    /// Something is waiting, but the session is locked: what it is comes after [`Order::Reveal`].
    Locked(Locked),
    /// The desktop asks for the screen.
    Show,
    /// What became of an answer.
    Result {
        /// The request it is about.
        id: String,
        /// The answer counted.
        ok: bool,
        /// One sentence about it.
        text: Words,
    },
}

/// What the screen says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Order<'a> {
    /// Tell me about requests.
    Subscribe,
    /// The person agreed.
    Approve {
        /// The request.
        id: &'a str,
        /// What was on the screen.
        hash: &'a str,
        /// How the person agreed.
        with: Needs,
    },
    /// The person did not agree.
    Refuse {
        /// The request.
        id: &'a str,
    },
    /// The password of the person behind the locked session was right.
    Reveal {
        /// Who it is.
        uid: u32,
    },
}

impl Order<'_> {
    /// The order as a line.
    pub fn line(&self) -> Vec<u8> {
        let mut line = serde_json::to_vec(self).expect("an order is always valid JSON");
        line.push(b'\n');
        line
    }
}

/// Go writes an empty list as `null`.
fn or_default<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(from: D) -> Result<T, D::Error> {
    Option::<T>::deserialize(from).map(Option::unwrap_or_default)
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Said {
    Both(Words),
    One(String),
}

#[derive(Deserialize)]
struct Line {
    ev: String,
    #[serde(default, deserialize_with = "or_default")]
    items: Vec<serde_json::Value>,
    locked: Option<Locked>,
    #[serde(default)]
    id: String,
    #[serde(default)]
    ok: bool,
    text: Option<Said>,
}

/// Understands a line. `Ok(None)` is something this version does not know. A request that cannot be
/// understood is left out: what cannot be shown cannot be approved.
pub fn understand(line: &[u8]) -> Result<Option<Event>, serde_json::Error> {
    let line: Line = serde_json::from_slice(line)?;
    Ok(match (line.ev.as_str(), line.locked) {
        // Whatever else the line says: as long as the session is locked, nothing of it is shown.
        ("pending", Some(locked)) => Some(Event::Locked(locked)),
        ("pending", None) => {
            let one = |v| match serde_json::from_value::<Pending>(v) {
                Ok(p) if !p.id.is_empty() && !p.hash.is_empty() && !p.title.is_empty() => Some(p),
                Ok(_) => {
                    eprintln!("a request without id, hash or title is left out");
                    None
                }
                Err(e) => {
                    eprintln!("a request that cannot be understood is left out: {e}");
                    None
                }
            };
            Some(Event::Pending(line.items.into_iter().filter_map(one).collect()))
        }
        ("show", _) => Some(Event::Show),
        ("result", _) => {
            let text = match line.text {
                Some(Said::Both(words)) => words,
                Some(Said::One(text)) => text.into(),
                None => Words::default(),
            };
            Some(Event::Result { id: line.id, ok: line.ok, text })
        }
        _ => None,
    })
}

/// Whether a line is the wish to show the screen. Needs no memory, whatever else is in the line.
pub fn is_show(line: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Head<'a> {
        ev: &'a str,
    }
    serde_json::from_slice(line).is_ok_and(|h: Head<'_>| h.ev == "show")
}

/// Cuts a stream into lines.
pub struct Lines {
    line: Vec<u8>,
    longest: usize,
    over: bool,
}

impl Lines {
    /// Lines of up to `longest` bytes; longer ones are reported as `None`.
    pub fn new(longest: usize) -> Self {
        Self { line: Vec::new(), longest, over: false }
    }

    /// Takes the next bytes and hands out every line that is complete.
    pub fn feed(&mut self, bytes: &[u8], mut each: impl FnMut(Option<&[u8]>)) {
        for piece in bytes.split_inclusive(|b| *b == b'\n') {
            let (piece, whole) = match piece.split_last() {
                Some((b'\n', rest)) => (rest, true),
                _ => (piece, false),
            };
            self.over |= self.line.len() + piece.len() > self.longest;
            if self.over {
                self.line = Vec::new();
            } else {
                self.line.extend_from_slice(piece);
            }
            if whole {
                each((!self.over).then_some(&self.line));
                self.line.clear();
                self.line.shrink_to(4096);
                self.over = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hale_ui::t;

    const REQUEST: &str = r#"{"id":"a","hash":"h","created":1,"expires":2,"uid":1000,
        "title":{"tr":"Kapatılacak","en":"Will be turned off"},
        "rows":[{"label":{"tr":"Ne","en":"What"},"text":{"tr":"Bu","en":"This"},"code":"x = 1"},{"label":{"tr":"Ne"},"text":null}],
        "undo":{"possible":true,"text":{"tr":"Evet","en":"Yes"}},"needs":"password","asked":{"who":"Memo","quote":"bak"}}"#;

    fn pending(items: &str) -> Vec<Pending> {
        let line = format!(r#"{{"ev":"pending","items":{items}}}"#).replace('\n', " ");
        match understand(line.as_bytes()).unwrap() {
            Some(Event::Pending(items)) => items,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn requests_are_understood() {
        let items = pending(&format!("[{REQUEST}]"));
        assert_eq!(items.len(), 1);
        let p = &items[0];
        assert_eq!((p.needs, p.uid, p.expires), (Needs::Password, 1000, 2));
        assert_eq!(p.title, t("Kapatılacak", "Will be turned off"));
        assert_eq!(p.rows[0].code.as_deref(), Some("x = 1"));
        assert_eq!(p.rows[1].text, Words::default());
        assert!(p.undo.possible);
        assert_eq!(pending("null"), []);
    }

    #[test]
    fn nobody_is_known_unless_the_system_service_says_so() {
        let asked = |asked: &str| {
            let old = r#"{"who":"Memo","quote":"bak"}"#;
            assert!(REQUEST.contains(old));
            pending(&format!("[{}]", REQUEST.replace(old, asked))).remove(0).asked
        };
        assert!(!asked(r#"{"who":"Memo","quote":"bak"}"#).known, "a missing word means no");
        assert!(!asked(r#"{"who":"Memo","known":null}"#).known);
        assert!(asked(r#"{"who":"Memo","known":true,"path":null}"#).known);
        let other =
            asked(r#"{"who":"kur.sh","known":false,"path":"/home/deniz/kur.sh","account":"deniz","quote":null}"#);
        assert_eq!(
            (other.path.as_str(), other.account.as_str(), other.quote.as_str()),
            ("/home/deniz/kur.sh", "deniz", "")
        );
        assert_eq!(asked("null"), Asked::default());
        assert_eq!(asked(r#"{"who":"Memo","known":true,"assistant":"Claude"}"#).assistant, "Claude");
        for odd in ["null", "7", r#"{"name":"Claude"}"#] {
            let read = asked(&format!(r#"{{"who":"Memo","known":true,"assistant":{odd}}}"#));
            assert!(read.known && read.assistant.is_empty(), "{odd}");
        }
        let odd = REQUEST.replace(r#""who":"Memo""#, r#""who":"Memo","known":"yes""#);
        assert_eq!(pending(&format!("[{odd}]")), [], "what is not clear is not shown");
    }

    #[test]
    fn a_locked_session_shows_nothing_but_a_number() {
        let line = |more: &str| {
            understand(format!(r#"{{"ev":"pending","items":[{}]{more}}}"#, REQUEST.replace('\n', " ")).as_bytes())
        };
        assert_eq!(
            line(r#","locked":{"uid":1000,"count":2}"#).unwrap(),
            Some(Event::Locked(Locked { uid: 1000, count: 2 }))
        );
        assert!(matches!(line(r#","locked":null"#).unwrap(), Some(Event::Pending(items)) if items.len() == 1));
        for odd in
            [r#","locked":true"#, r#","locked":{}"#, r#","locked":{"uid":1000}"#, r#","locked":{"uid":-1,"count":2}"#]
        {
            assert!(line(odd).is_err(), "{odd}");
        }
    }

    #[test]
    fn what_cannot_be_understood_is_never_shown() {
        for broken in [
            REQUEST.replace("\"password\"", "\"nothing\""),
            REQUEST.replace("\"expires\":2,", ""),
            REQUEST.replace("\"hash\":\"h\"", "\"hash\":\"\""),
            REQUEST.replace("\"uid\":1000", "\"uid\":-1"),
            REQUEST.replace(r#"{"tr":"Kapatılacak","en":"Will be turned off"}"#, "{}"),
        ] {
            assert_eq!(pending(&format!("[{broken}, {REQUEST}]")).len(), 1, "{broken}");
        }
        assert!(understand(b"{\"ev\":").is_err());
        assert_eq!(understand(br#"{"ev":"later","x":1}"#).unwrap(), None);
    }

    #[test]
    fn results_come_with_words() {
        let result = |line: &str| match understand(line.as_bytes()).unwrap() {
            Some(Event::Result { id, ok, text }) => (id, ok, text),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            result(r#"{"ev":"result","id":"a","ok":true,"text":{"tr":"Evet","en":"Yes"}}"#),
            ("a".to_owned(), true, t("Evet", "Yes"))
        );
        assert_eq!(result(r#"{"ev":"result","id":"a","ok":false,"text":"No"}"#).2, "No".into());
    }

    #[test]
    fn orders_have_the_form_of_the_contract() {
        let line = |o: Order<'_>| String::from_utf8(o.line()).unwrap();
        assert_eq!(line(Order::Subscribe), "{\"op\":\"subscribe\"}\n");
        assert_eq!(
            line(Order::Approve { id: "a", hash: "h", with: Needs::Hold }),
            "{\"op\":\"approve\",\"id\":\"a\",\"hash\":\"h\",\"with\":\"hold\"}\n"
        );
        assert_eq!(line(Order::Refuse { id: "a" }), "{\"op\":\"refuse\",\"id\":\"a\"}\n");
        assert_eq!(line(Order::Reveal { uid: 1000 }), "{\"op\":\"reveal\",\"uid\":1000}\n");
    }

    #[test]
    fn a_show_is_recognized_without_reading_the_rest() {
        assert!(is_show(br#"{"ev":"show"}"#));
        assert!(!is_show(br#"{"ev":"pending","items":[{"ev":"show"}]}"#));
        assert!(!is_show(b"show"));
    }

    #[test]
    fn lines_are_put_together() {
        let mut lines = Lines::new(8);
        let mut got = Vec::new();
        for piece in ["on", "e\ntwo\n", "far too long", " a line\nfour\n", "\n12345678\n123456789\n5"] {
            lines.feed(piece.as_bytes(), |l| got.push(l.map(|l| String::from_utf8(l.to_vec()).unwrap())));
        }
        let some = |s: &str| Some(s.to_owned());
        assert_eq!(got, [some("one"), some("two"), None, some("four"), some(""), some("12345678"), None]);
    }
}
