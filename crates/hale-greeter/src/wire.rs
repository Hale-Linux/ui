//! What is said between a login screen and greetd: a length, then JSON. See greetd-ipc(7).

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use zeroize::Zeroizing;

/// The longest message anybody may send us.
const LONGEST: usize = 64 * 1024;

/// What we ask of greetd.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Somebody with this name wants to log in.
    Create(String),
    /// The answer to a question; nothing for a message that asks nothing.
    Answer(Option<hale_ui::Secret>),
    /// Everything is settled: start this command with these variables once we have ended.
    Start {
        /// The words of the command. A shell joins them again, so none may need quotes.
        cmd: Vec<String>,
        /// `NAME=value`, known to PAM too.
        env: Vec<String>,
    },
    /// Forget this login.
    Cancel,
}

/// What greetd says.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Reply {
    /// It is done. After a login has begun: the person is who they say.
    Success,
    /// It is not.
    Error {
        /// Whether it was the person's answer.
        error_type: Trouble,
        /// For the journal.
        description: String,
    },
    /// PAM asks or tells something. Everything has to be answered before it goes on.
    AuthMessage {
        /// How it wants to be treated.
        auth_message_type: Style,
        /// Its words, in the language of the system.
        auth_message: String,
    },
}

/// Why something failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    /// A wrong answer.
    AuthError,
    /// Anything else.
    Error,
}

/// The four things PAM can say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// A question whose answer may be seen.
    Visible,
    /// A question whose answer is secret.
    Secret,
    /// Good to know.
    Info,
    /// Something is wrong.
    Error,
}

impl Request {
    /// The message as bytes. What it holds is wiped when it is dropped.
    pub fn frame(&self) -> Zeroizing<Vec<u8>> {
        #[derive(Serialize)]
        #[serde(tag = "type")]
        enum Plain<'a> {
            #[serde(rename = "create_session")]
            Create { username: &'a str },
            #[serde(rename = "start_session")]
            Start { cmd: &'a [String], env: &'a [String] },
            #[serde(rename = "cancel_session")]
            Cancel,
        }
        let plain = |p: Plain<'_>| serde_json::to_vec(&p).expect("plain strings are always JSON");
        let body = match self {
            Request::Create(name) => Zeroizing::new(plain(Plain::Create { username: name })),
            Request::Start { cmd, env } => Zeroizing::new(plain(Plain::Start { cmd, env })),
            Request::Cancel => Zeroizing::new(plain(Plain::Cancel)),
            Request::Answer(answer) => answered(answer.as_ref().map(|a| a.reveal())),
        };
        let mut all = Zeroizing::new(Vec::with_capacity(4 + body.len()));
        all.extend_from_slice(&(body.len() as u32).to_ne_bytes());
        all.extend_from_slice(&body);
        all
    }
}

/// Writes the JSON by hand, in one piece of memory that never has to grow: no copy is left behind.
fn answered(answer: Option<&str>) -> Zeroizing<Vec<u8>> {
    const HEAD: &[u8] = br#"{"type":"post_auth_message_response","response":"#;
    let mut out = Zeroizing::new(Vec::with_capacity(HEAD.len() + 6 * answer.map_or(0, str::len) + 8));
    out.extend_from_slice(HEAD);
    let Some(answer) = answer else {
        out.extend_from_slice(b"null}");
        return out;
    };
    out.push(b'"');
    for b in answer.bytes() {
        match b {
            b'"' | b'\\' => out.extend_from_slice(&[b'\\', b]),
            0..0x20 => {
                let hex = |n: u8| b"0123456789abcdef"[usize::from(n)];
                out.extend_from_slice(&[b'\\', b'u', b'0', b'0', hex(b >> 4), hex(b & 15)]);
            }
            _ => out.push(b),
        }
    }
    out.extend_from_slice(b"\"}");
    out
}

/// Sends a request and waits for what greetd says to it. PAM may take its time.
pub fn ask(greetd: &mut (impl Read + Write), request: &Request) -> io::Result<Reply> {
    greetd.write_all(&request.frame())?;
    greetd.flush()?;
    let mut length = [0; 4];
    greetd.read_exact(&mut length)?;
    let length = u32::from_ne_bytes(length) as usize;
    if length > LONGEST {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "greetd sent a message that is too long"));
    }
    let mut body = vec![0; length];
    greetd.read_exact(&mut body)?;
    serde_json::from_slice(&body).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hale_ui::Secret;
    use serde_json::{Value, json};

    fn body(request: &Request) -> Value {
        let frame = request.frame();
        let length = u32::from_ne_bytes(frame[..4].try_into().unwrap()) as usize;
        assert_eq!(length, frame.len() - 4);
        serde_json::from_slice(&frame[4..]).unwrap()
    }

    #[test]
    fn requests_have_the_form_greetd_reads() {
        assert_eq!(body(&Request::Create("deniz".into())), json!({"type": "create_session", "username": "deniz"}));
        assert_eq!(body(&Request::Cancel), json!({"type": "cancel_session"}));
        assert_eq!(body(&Request::Answer(None)), json!({"type": "post_auth_message_response", "response": null}));
        let start = Request::Start { cmd: vec!["a".into(), "b".into()], env: vec!["C=d".into()] };
        assert_eq!(body(&start), json!({"type": "start_session", "cmd": ["a", "b"], "env": ["C=d"]}));
    }

    #[test]
    fn a_secret_arrives_as_it_was_typed() {
        for secret in ["", "gizli", "\"tırnak\" \\ ve\tsekme\u{1}", "şğıİöçü €", "\u{7f}🜁"] {
            let got = body(&Request::Answer(Some(Secret::new(secret.into()))));
            assert_eq!(got["response"], json!(secret));
            let frame = Request::Answer(Some(Secret::new(secret.into()))).frame();
            assert!(frame.capacity() >= frame.len());
        }
    }

    #[test]
    fn replies_are_understood() {
        let reply = |v: Value| serde_json::from_value::<Reply>(v);
        assert_eq!(reply(json!({"type": "success"})).unwrap(), Reply::Success);
        let told = json!({"type": "auth_message", "auth_message_type": "secret", "auth_message": "Password: "});
        let secret = Reply::AuthMessage { auth_message_type: Style::Secret, auth_message: "Password: ".into() };
        assert_eq!(reply(told).unwrap(), secret);
        let wrong = json!({"type": "error", "error_type": "auth_error", "description": "pam_authenticate: AUTH_ERR"});
        assert!(matches!(reply(wrong).unwrap(), Reply::Error { error_type: Trouble::AuthError, .. }));
        assert!(reply(json!({"type": "dance"})).is_err());
    }

    #[test]
    fn a_message_without_end_is_refused() {
        struct Two(Vec<u8>);
        impl Read for Two {
            fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
                let n = to.len().min(self.0.len());
                to[..n].copy_from_slice(&self.0[..n]);
                self.0.drain(..n);
                Ok(n)
            }
        }
        impl Write for Two {
            fn write(&mut self, from: &[u8]) -> io::Result<usize> {
                Ok(from.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        assert!(ask(&mut Two(u32::MAX.to_ne_bytes().to_vec()), &Request::Cancel).is_err());
        assert!(ask(&mut Two(Vec::new()), &Request::Cancel).is_err());
    }
}
