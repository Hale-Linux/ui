//! The conversation with polkit's own helper, which runs PAM as root and tells polkitd how it went.
//! Only the window has it, so a password never leaves the process it was typed in, except to PAM.

use hale_ui::Secret;
use std::{
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
};
use zeroize::Zeroizing;

/// Where systemd starts the helper for whoever connects (polkit 127).
pub const SOCKET: &str = "/run/polkit/agent-helper.socket";
/// The older way: a program that is root by itself.
const PROGRAM: &str = "/usr/lib/polkit-1/polkit-agent-helper-1";
/// polkit's helper reads an answer into a buffer of PAM_MAX_RESP_SIZE bytes, with the end of the line.
const LONGEST: usize = 510;

/// What the helper says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// PAM asks; the answer is secret unless `visible`.
    Asks {
        /// Its words.
        words: String,
        /// The answer may be seen.
        visible: bool,
    },
    /// PAM tells something.
    Tells {
        /// Its words.
        words: String,
        /// It is bad news.
        bad: bool,
    },
    /// It is over. polkitd knows it already when it went well.
    Over(bool),
}

/// The helper at the other end.
pub struct Helper {
    input: Input,
    output: Box<dyn BufRead + Send>,
}

enum Input {
    Socket(UnixStream),
    Program(ChildStdin, Child),
}

/// Our half that writes. It can be used while another thread waits for the helper's words.
pub struct Mouth(Input);

/// Our half that listens.
pub struct Ear(Box<dyn BufRead + Send>);

impl Helper {
    /// Starts a conversation about whether `user` may do what `cookie` stands for.
    pub fn start(socket: PathBuf, user: &str, cookie: &str) -> io::Result<Self> {
        let clean = |s: &str| !s.is_empty() && !s.contains(['\n', '\0']);
        if !clean(user) || !clean(cookie) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a name or cookie that cannot be sent"));
        }
        if let Ok(mut stream) = UnixStream::connect(&socket) {
            stream.write_all(format!("{user}\n{cookie}\n").as_bytes())?;
            let output = Box::new(BufReader::new(stream.try_clone()?));
            return Ok(Self { input: Input::Socket(stream), output });
        }
        let mut child =
            Command::new(PROGRAM).arg(user).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().map_err(|e| {
                io::Error::new(e.kind(), format!("neither {} nor {PROGRAM} answers: {e}", socket.display()))
            })?;
        let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(io::Error::other("the helper has no pipes"));
        };
        input.write_all(format!("{cookie}\n").as_bytes())?;
        Ok(Self { input: Input::Program(input, child), output: Box::new(BufReader::new(output)) })
    }

    /// Both halves.
    pub fn split(self) -> (Mouth, Ear) {
        (Mouth(self.input), Ear(self.output))
    }
}

impl Mouth {
    /// Answers the last question.
    pub fn answer(&mut self, answer: &Secret) -> io::Result<()> {
        // In one piece, so that no copy stays behind in a buffer.
        let text = answer.reveal().as_bytes();
        let text = &text[..text.len().min(LONGEST)];
        let mut line = Zeroizing::new(Vec::with_capacity(text.len() + 1));
        line.extend(text.iter().map(|b| if *b == b'\n' || *b == 0 { b' ' } else { *b }));
        line.push(b'\n');
        match &mut self.0 {
            Input::Socket(s) => s.write_all(&line),
            Input::Program(p, _) => p.write_all(&line).and_then(|()| p.flush()),
        }
    }
}

impl Drop for Mouth {
    fn drop(&mut self) {
        match &mut self.0 {
            Input::Socket(s) => {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
            Input::Program(_, child) => {
                // It belongs to root and ends when its input does; only our entry of it has to go.
                let _ = child.try_wait();
            }
        }
    }
}

impl Ear {
    /// Waits for the next thing it says. The end of the conversation without a word is a failure.
    pub fn listen(&mut self) -> Heard {
        loop {
            let mut line = Vec::new();
            match self.0.by_ref_limited(&mut line) {
                Ok(0) | Err(_) => return Heard::Over(false),
                Ok(_) => {}
            }
            let line = String::from_utf8_lossy(&line);
            if let Some(heard) = understand(line.trim_end_matches(['\n', '\r'])) {
                return heard;
            }
        }
    }
}

trait Limited {
    fn by_ref_limited(&mut self, line: &mut Vec<u8>) -> io::Result<usize>;
}

impl Limited for Box<dyn BufRead + Send> {
    /// One line, but never more than 64 KiB of it.
    fn by_ref_limited(&mut self, line: &mut Vec<u8>) -> io::Result<usize> {
        io::Read::take(self.as_mut(), 64 * 1024).read_until(b'\n', line)
    }
}

fn understand(line: &str) -> Option<Heard> {
    let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
    let words = || plain(rest);
    match word {
        "PAM_PROMPT_ECHO_OFF" => Some(Heard::Asks { words: words(), visible: false }),
        "PAM_PROMPT_ECHO_ON" => Some(Heard::Asks { words: words(), visible: true }),
        "PAM_ERROR_MSG" => Some(Heard::Tells { words: words(), bad: true }),
        "PAM_TEXT_INFO" => Some(Heard::Tells { words: words(), bad: false }),
        "SUCCESS" => Some(Heard::Over(true)),
        "FAILURE" => Some(Heard::Over(false)),
        _ => None,
    }
}

/// Undoes `g_strescape`: everything but plain ASCII was written as `\n`, `\"` or `\303`.
fn plain(text: &str) -> String {
    let (bytes, mut out, mut i) = (text.as_bytes(), Vec::new(), 0);
    while i < bytes.len() {
        if bytes[i] != b'\\' || i + 1 == bytes.len() {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        i += 1;
        let octal = bytes[i..].iter().take(3).take_while(|b| (b'0'..=b'7').contains(b)).count();
        if octal > 0 {
            let value = bytes[i..i + octal].iter().fold(0u32, |v, b| v * 8 + u32::from(b - b'0'));
            out.push(value as u8);
            i += octal;
            continue;
        }
        out.push(match bytes[i] {
            b'n' => b'\n',
            b't' => b'\t',
            b'r' => b'\r',
            b'b' => 8,
            b'f' => 12,
            b'v' => 11,
            other => other,
        });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn its_lines_are_understood() {
        let asks = |words: &str, visible| Some(Heard::Asks { words: words.into(), visible });
        assert_eq!(understand("PAM_PROMPT_ECHO_OFF Password: "), asks("Password: ", false));
        assert_eq!(understand("PAM_PROMPT_ECHO_ON \\\"Kod\\\": "), asks("\"Kod\": ", true));
        let tells = Some(Heard::Tells { words: "Parmağını koy\nşimdi".into(), bad: false });
        assert_eq!(understand("PAM_TEXT_INFO Parma\\304\\237\\304\\261n\\304\\261 koy\\n\\305\\237imdi"), tells);
        assert_eq!(understand("SUCCESS"), Some(Heard::Over(true)));
        assert_eq!(understand("FAILURE"), Some(Heard::Over(false)));
        assert_eq!(understand("something else"), None);
        assert_eq!(plain("a\\"), "a\\");
    }

    #[test]
    fn a_whole_conversation() {
        let path = std::env::temp_dir().join(format!("hale-auth-helper-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let other = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap);
            let who = (lines.next().unwrap(), lines.next().unwrap());
            (&stream).write_all(b"PAM_PROMPT_ECHO_OFF Password: \n").unwrap();
            let answer = lines.next().unwrap();
            (&stream).write_all(b"PAM_ERROR_MSG no\nFAILURE\n").unwrap();
            (who, answer)
        });
        let (mut mouth, mut ear) = Helper::start(path.clone(), "deniz", "1-cookie").unwrap().split();
        assert!(matches!(ear.listen(), Heard::Asks { visible: false, .. }));
        mouth.answer(&Secret::new("gizli ş".into())).unwrap();
        assert_eq!(ear.listen(), Heard::Tells { words: "no".into(), bad: true });
        assert_eq!(ear.listen(), Heard::Over(false));
        assert_eq!(ear.listen(), Heard::Over(false), "the end stays the end");
        let (who, answer) = other.join().unwrap();
        assert_eq!((who.0.as_str(), who.1.as_str(), answer.as_str()), ("deniz", "1-cookie", "gizli ş"));
        std::fs::remove_file(path).unwrap();
        assert!(Helper::start("/nonexistent".into(), "a\nb", "c").is_err());
    }
}
