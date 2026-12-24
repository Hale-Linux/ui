//! The window: one question, answered with a password or with no.

use crate::{
    actions::{Fact, Told, tell},
    asker::Asker,
    helper::Heard,
    order::{Order, Outcome},
};
use hale_told::Question;
use hale_ui::{App, Code, Cx, Env, Key, Node, Press, Secret, Sender, Words, same, t};
use std::{collections::VecDeque, sync::mpsc};

/// Everything that can happen.
#[derive(Clone, Debug)]
pub enum Msg {
    /// The helper said something, in this conversation.
    Heard(u32, Heard),
    /// The field holds something else now.
    Typed(Secret),
    /// Enter, or the main action.
    Submit,
    /// Shows what is typed, or hides it.
    Show,
    /// Shows everything that is known about the question.
    Details,
    /// The next person whose password would do.
    Person,
    /// Esc.
    Refuse,
    /// So many other questions wait now.
    Waiting(usize),
    /// Nobody wants to know any more.
    TakenBack,
    /// The window has left the screen.
    Gone,
}

/// Somebody whose password would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// The name to log in with.
    pub login: String,
    /// The full name.
    pub name: String,
    /// It is the one who sits here.
    pub me: bool,
}

/// How far it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The helper gets ready.
    Opening,
    /// It waits for an answer.
    Asked,
    /// It looks at the answer.
    Checking,
    /// It does not even ask. Enter tries again.
    Stuck,
    /// It is decided; the window goes.
    Over,
}

/// Starts a conversation: for whom, its number, and where to put what is heard. Returns where to put answers.
pub type Talk = Box<dyn FnMut(&Person, u32, Sender<Msg>) -> Option<mpsc::Sender<Secret>>>;

/// What is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    /// Who asks: `Discover izin istiyor`.
    pub who: Words,
    /// What will happen, or what is needed.
    pub what: Words,
    /// More about it.
    pub note: Option<Words>,
    /// The things it is about.
    pub facts: Vec<Fact>,
    /// Shown on demand.
    pub details: Vec<Fact>,
    /// The main action: `İzin ver`.
    pub action: Words,
    /// Why the password: `Bunun için parolan gerekiyor`.
    pub why: Words,
    /// It is answered with yes or no only.
    pub no_answer: bool,
}

/// The window.
pub struct Window {
    talk: Option<Talk>,
    mouth: Option<mpsc::Sender<Secret>>,
    tell: Box<dyn FnMut(Outcome, Secret)>,
    conversation: u32,
    /// Submitted before it was asked for.
    held: Option<Secret>,
    /// Something was asked in this conversation.
    asked: bool,
    outcome: Outcome,
    pub(crate) people: VecDeque<Person>,
    pub(crate) page: Page,
    pub(crate) step: Step,
    pub(crate) typed: Secret,
    pub(crate) shown: bool,
    pub(crate) visible: bool,
    pub(crate) question: Question,
    pub(crate) said: Option<(Words, bool)>,
    pub(crate) failed: bool,
    pub(crate) details: bool,
    pub(crate) waiting: usize,
}

/// How long the window takes to leave, and a little more.
const LEAVE: f64 = 160.0;

impl Window {
    /// Asks for polkit. `tell` hears once how it went.
    pub fn new(
        order: &Order,
        asker: Option<&Asker>,
        people: Vec<Person>,
        talk: Talk,
        mut tell_: impl FnMut(Outcome) + 'static,
    ) -> Self {
        let mut w = Self::any(page_of(order, asker), Some(talk), Box::new(move |outcome, _| tell_(outcome)));
        w.people = people.into();
        w.waiting = order.waiting;
        w
    }

    /// Asks for an answer that is handed to `tell` as it is.
    pub fn ask(page: Page, question: Question, visible: bool, tell: impl FnMut(Outcome, Secret) + 'static) -> Self {
        let mut w = Self::any(page, None, Box::new(tell));
        w.step = Step::Asked;
        w.asked = true;
        w.question = question;
        w.visible = visible;
        w
    }

    fn any(page: Page, talk: Option<Talk>, tell: Box<dyn FnMut(Outcome, Secret)>) -> Self {
        Self {
            talk,
            mouth: None,
            tell,
            conversation: 0,
            held: None,
            asked: false,
            outcome: Outcome::Failed,
            people: VecDeque::new(),
            page,
            step: Step::Opening,
            typed: Secret::default(),
            shown: false,
            visible: false,
            question: hale_told::question(""),
            said: None,
            failed: false,
            details: false,
            waiting: 0,
        }
    }

    /// The person whose password is asked for.
    pub(crate) fn who(&self) -> Option<&Person> {
        self.people.front()
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.step == Step::Checking || self.held.is_some()
    }

    pub(crate) fn can_submit(&self) -> bool {
        let written = !self.typed.is_empty() || self.page.no_answer;
        match self.step {
            Step::Asked | Step::Opening | Step::Stuck => written && self.held.is_none(),
            Step::Checking | Step::Over => false,
        }
    }

    fn begin(&mut self, cx: &mut Cx<Msg>) {
        self.conversation += 1;
        self.step = Step::Opening;
        self.asked = false;
        self.question = hale_told::question("");
        self.visible = false;
        let number = self.conversation;
        // Dropping the old one ends its conversation.
        self.mouth = None;
        let Some(who) = self.people.front() else {
            self.stuck();
            return;
        };
        self.mouth = self.talk.as_mut().and_then(|talk| talk(who, number, cx.sender()));
        if self.mouth.is_none() {
            self.stuck();
        }
    }

    fn stuck(&mut self) {
        self.step = Step::Stuck;
        self.held = None;
        self.failed = true;
        let words = t("Parola denetlenemiyor. Yeniden dene", "The password cannot be checked. Try again");
        self.said.get_or_insert((words, true));
    }

    fn heard(&mut self, heard: Heard, cx: &mut Cx<Msg>) {
        match heard {
            Heard::Asks { words, visible } => {
                self.question = hale_told::question(&words);
                self.visible = visible;
                self.asked = true;
                self.step = Step::Asked;
                if let Some(answer) = self.held.take() {
                    if self.question.password && !visible {
                        self.send(answer);
                    } else {
                        // What was typed was meant for the password; this is another question.
                        self.typed = Secret::default();
                    }
                }
            }
            Heard::Tells { words, bad } => {
                let words = hale_told::notice(&words);
                if !words.is_empty() {
                    self.said = Some((words, bad));
                    self.failed |= bad;
                }
            }
            Heard::Over(true) => self.leave(Outcome::Granted, cx),
            Heard::Over(false) if self.asked || self.said.is_some() => {
                self.failed = true;
                // PAM's modules explain only some refusals themselves, such as a locked account.
                if self.said.as_ref().is_none_or(|(_, bad)| !bad) {
                    self.said = Some((t("Parola yanlış. Yeniden dene", "Wrong password. Try again"), true));
                }
                let again = self.asked;
                self.typed = Secret::default();
                self.shown = false;
                if again { self.begin(cx) } else { self.stuck() }
            }
            Heard::Over(false) => self.stuck(),
        }
    }

    fn send(&mut self, answer: Secret) {
        self.step = Step::Checking;
        self.failed = false;
        self.said = None;
        self.typed = Secret::default();
        self.shown = false;
        if self.mouth.as_ref().is_none_or(|m| m.send(answer).is_err()) {
            self.stuck();
        }
    }

    fn submit(&mut self, cx: &mut Cx<Msg>) {
        if !self.can_submit() {
            return;
        }
        let answer = std::mem::take(&mut self.typed);
        if self.talk.is_none() {
            (self.tell)(Outcome::Granted, answer);
            self.outcome = Outcome::Granted;
            return self.go(cx);
        }
        match self.step {
            Step::Asked => self.send(answer),
            Step::Stuck => {
                self.said = None;
                self.failed = false;
                self.held = Some(answer);
                self.begin(cx);
            }
            _ => self.held = Some(answer),
        }
    }

    fn leave(&mut self, outcome: Outcome, cx: &mut Cx<Msg>) {
        if self.step != Step::Over {
            self.outcome = outcome;
            (self.tell)(outcome, Secret::default());
            self.go(cx);
        }
    }

    /// The window goes; everything typed goes at once.
    fn go(&mut self, cx: &mut Cx<Msg>) {
        self.step = Step::Over;
        self.mouth = None;
        self.typed = Secret::default();
        self.held = None;
        self.failed = false;
        self.said = None;
        cx.unfocus();
        cx.after(LEAVE, Msg::Gone);
    }
}

impl App for Window {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        if self.talk.is_some() {
            self.begin(cx);
        }
    }

    fn view(&self, env: &Env) -> Node<Msg> {
        crate::view::view(self, env)
    }

    fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
        if self.step == Step::Over && !matches!(msg, Msg::Gone) {
            return;
        }
        match msg {
            Msg::Heard(number, heard) if number == self.conversation => self.heard(heard, cx),
            Msg::Heard(..) => {}
            Msg::Typed(text) => {
                self.typed = text;
                if self.failed && !self.typed.is_empty() {
                    self.failed = false;
                    self.said = None;
                }
            }
            Msg::Submit => self.submit(cx),
            // After a click on a word the keyboard belongs to the field again.
            Msg::Show => {
                self.shown = !self.shown;
                cx.unfocus();
            }
            Msg::Details => {
                self.details = !self.details;
                cx.unfocus();
            }
            Msg::Person => {
                self.people.rotate_left(1);
                self.typed = Secret::default();
                self.held = None;
                self.failed = false;
                self.said = None;
                self.begin(cx);
                cx.unfocus();
            }
            Msg::Refuse | Msg::TakenBack => self.leave(Outcome::Refused, cx),
            Msg::Waiting(n) => self.waiting = n,
            Msg::Gone => cx.quit(i32::from(self.outcome != Outcome::Granted)),
        }
    }

    fn key(&mut self, key: &Key, cx: &mut Cx<Msg>) {
        // With Ctrl and Alt it is meant for the approval screen.
        if key.press == Press::Down && key.code == Code::Escape && !key.mods.ctrl && !key.mods.alt {
            self.update(Msg::Refuse, cx);
        }
    }
}

/// Everything about a question of polkit, in words.
fn page_of(order: &Order, asker: Option<&Asker>) -> Page {
    let Told { what, note, facts } = tell(order);
    let mut details = Vec::new();
    let mut add = |name: Words, value: String, code: bool| {
        if !value.is_empty() {
            details.push(Fact { name, value, code });
        }
    };
    if let Some(a) = asker {
        add(t("Soran", "Asked by"), hale_told::clean(&a.command), true);
        add(t("Süreç", "Process"), a.pid.to_string(), false);
    }
    add(t("İşlem", "Action"), hale_told::clean(&order.action), true);
    if note.as_ref() != Some(&same(hale_told::clean(&order.message))) {
        add(t("Açıklama", "Description"), hale_told::clean(&order.message), false);
    }
    let who = asker.map_or_else(|| t("Bir program izin istiyor", "A program asks for permission"), Asker::sentence);
    Page {
        who,
        what,
        note,
        facts,
        details,
        action: t("İzin ver", "Allow"),
        why: t("Bunun için parolan gerekiyor", "This needs your password"),
        no_answer: false,
    }
}
