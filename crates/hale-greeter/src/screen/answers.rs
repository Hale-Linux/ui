//! What greetd and PAM say, and what the screen makes of it.

use super::{About, LEAVE, Msg, READ, Said, Scene, Screen, Step};
use crate::{
    desktop,
    talk::Heard,
    wire::{Reply, Request, Style, Trouble},
};
use hale_ui::{Cx, Mood, Words, t};

impl Screen {
    pub(super) fn start(&mut self) {
        self.step = Step::Starting;
        self.send(Request::Start { cmd: desktop::command(), env: desktop::environment() });
    }

    pub(super) fn heard(&mut self, heard: Heard, cx: &mut Cx<Msg>) {
        let Some((conversation, about)) = self.pending.pop_front() else { return };
        if conversation != self.conversation {
            return;
        }
        let reply = match heard {
            Ok(reply) => reply,
            Err(e) => {
                eprintln!("greetd cannot be reached: {e}");
                self.stop(t("Oturum açma hizmeti yanıt vermiyor", "The login service does not answer"));
                return;
            }
        };
        match (about, reply) {
            (About::Cancel, _) => {}
            (About::Start, Reply::Success) => {
                let mut mood = Mood::Night;
                if let Some(who) = &self.who {
                    self.outside.remember(&who.login);
                    mood = self.outside.mood(&who.login);
                }
                self.scene = Scene::Opening(mood);
                cx.after(LEAVE, Msg::Leave);
            }
            (About::Start, reply) => {
                eprintln!("greetd did not start the desktop: {reply:?}");
                self.stop(t("Masaüstü açılamadı, bir daha dene", "The desktop could not be opened, try again"));
            }
            (About::Login, Reply::Success) => {
                if self.asked && self.said.is_empty() {
                    self.start();
                } else {
                    // An account without a password must not open by itself, and a warning needs a reader.
                    self.step = Step::Accepted;
                    if self.asked {
                        cx.after(READ, Msg::Read(self.conversation));
                    }
                }
            }
            (About::Login, Reply::AuthMessage { auth_message_type, auth_message }) => {
                self.told(auth_message_type, &auth_message, cx);
            }
            (About::Login, Reply::Error { error_type, description }) => self.refused(error_type, &description, cx),
        }
    }

    pub(super) fn told(&mut self, style: Style, message: &str, cx: &mut Cx<Msg>) {
        match style {
            Style::Info | Style::Error => {
                let words = hale_told::notice(message);
                if !words.is_empty() {
                    self.say(words, style == Style::Error);
                }
                self.send(Request::Answer(None));
            }
            Style::Visible | Style::Secret => {
                self.asked = true;
                self.style = style;
                self.question = hale_told::question(message);
                self.step = Step::Asked;
                if self.question.password
                    && let Some(answer) = self.held.take()
                {
                    self.step = Step::Checking;
                    self.send(Request::Answer(Some(answer)));
                } else {
                    cx.unfocus();
                }
            }
        }
    }

    pub(super) fn refused(&mut self, trouble: Trouble, description: &str, cx: &mut Cx<Msg>) {
        self.held = None;
        if trouble == Trouble::Error {
            eprintln!("greetd: {description}");
            let words = if description.contains("NEW_AUTHTOK_REQD") {
                t(
                    "Parolanın süresi dolmuş. Yenisini belirlemek için Ctrl+Alt+F2 tuşlarına bas ve orada oturum aç",
                    "Your password has expired. To set a new one, press Ctrl+Alt+F2 and log in there",
                )
            } else {
                t("Oturum açılamadı", "Logging in did not work")
            };
            self.stop(words);
            return;
        }
        let words = if !self.question.password {
            t("Yanıt kabul edilmedi", "The answer was not accepted")
        } else if self.people.iter().any(|p| self.who.as_ref() == Some(p)) {
            t("Parola doğru değil", "Wrong password")
        } else {
            t("Ad ya da parola doğru değil", "Wrong name or password")
        };
        if !self.asked {
            // It did not even ask, so asking again would go round in circles.
            self.stop(words);
            return;
        }
        self.failed = true;
        self.said.insert(0, Said { words, bad: true });
        self.said.truncate(3);
        self.begin();
        cx.unfocus();
    }

    /// Something other than a wrong answer went wrong; the next Enter tries again.
    pub(super) fn stop(&mut self, words: Words) {
        self.held = None;
        self.step = Step::Stuck;
        self.failed = true;
        self.say(words, true);
    }
}
