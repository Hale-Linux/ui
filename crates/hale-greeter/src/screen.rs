//! What happens on the login screen: who is it, what does PAM ask, and what comes after.

use crate::{
    desktop,
    people::{Person, is_login},
    system::{Battery, Layout, Moment, Outside, Power},
    talk::Heard,
    wire::{Reply, Request, Style, Trouble},
};
use hale_told::Question;
use hale_ui::{App, Code, Cx, Env, Key, Node, Press, Secret, Sender, Words, t};
use std::{collections::VecDeque, sync::mpsc};

/// Everything that can happen.
#[derive(Clone, Debug)]
pub enum Msg {
    /// The picture of the boot screen was shown; go on from there.
    Rise,
    /// Look at the clock and the battery.
    Tick,
    /// greetd answered.
    Heard(Heard),
    /// The field holds something else now.
    Typed(Secret),
    /// The name holds something else now.
    Named(String),
    /// Enter, or the main action.
    Submit,
    /// Shows what is typed, or hides it.
    Show,
    /// The next keyboard layout.
    Layout,
    /// Shows everybody who can log in.
    People,
    /// This one of them; one past the last is somebody who is not listed.
    Pick(usize),
    /// Back from the list.
    Back,
    /// Sleep, restart or switch off.
    Power(Power),
    /// That was refused, or it is under way.
    PowerDone(Power, Result<(), String>),
    /// There was time enough to read what PAM said in this conversation.
    Read(u32),
    /// The last picture is on the screen.
    Leave,
}

/// Which picture is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Scene {
    /// The last picture of the boot screen, for a moment.
    Boot,
    /// The line to log in on.
    Login,
    /// The list of people on that line.
    People,
    /// Back at the picture of the boot screen, with these words.
    Leaving(Words),
}

/// How far the login is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    /// The name has to be written first.
    Name,
    /// PAM gets its question ready.
    Opening,
    /// PAM waits for an answer.
    Asked,
    /// PAM looks at the answer.
    Checking,
    /// It did not even ask. Enter tries again.
    Stuck,
    /// It is the right person, but there is something to read first.
    Accepted,
    /// The desktop is being started.
    Starting,
}

/// A sentence below the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Said {
    pub words: Words,
    pub bad: bool,
}

/// What a request was for, to understand the reply.
#[derive(Clone, Copy, PartialEq, Eq)]
enum About {
    Login,
    Start,
    Cancel,
}

type Connect = Box<dyn FnOnce(Sender<Msg>) -> mpsc::Sender<Request>>;

/// The login screen.
pub struct Screen {
    outside: Box<dyn Outside>,
    connect: Option<Connect>,
    shown_first: Option<Box<dyn FnOnce()>>,
    greetd: Option<mpsc::Sender<Request>>,
    /// Requests without a reply yet, and the conversation each belongs to.
    pending: VecDeque<(u32, About)>,
    conversation: u32,
    /// Submitted before PAM asked for it.
    held: Option<Secret>,
    /// Something was asked in this conversation.
    asked: bool,
    current: usize,
    pub(crate) scene: Scene,
    pub(crate) step: Step,
    pub(crate) people: Vec<Person>,
    pub(crate) who: Option<Person>,
    pub(crate) typed: Secret,
    pub(crate) name: String,
    pub(crate) shown: bool,
    pub(crate) style: Style,
    pub(crate) question: Question,
    pub(crate) said: Vec<Said>,
    pub(crate) failed: bool,
    pub(crate) now: Moment,
    pub(crate) battery: Option<Battery>,
    pub(crate) layouts: Vec<Layout>,
    pub(crate) pictures: crate::view::Pictures,
}

/// How long the picture of the boot screen stands still, in milliseconds.
const HOLD: f64 = 60.0;
/// How long a last sentence of PAM can be read before the desktop starts.
const READ: f64 = 8000.0;
/// How long the way back to the picture of the boot screen takes, and a little more.
const LEAVE: f64 = 480.0;

impl Screen {
    /// A login screen for the world `outside`. `connect` opens the way to greetd.
    pub fn new(
        outside: impl Outside + 'static,
        connect: impl FnOnce(Sender<Msg>) -> mpsc::Sender<Request> + 'static,
    ) -> Self {
        let (now, battery, layouts) = (outside.now(), outside.battery(), outside.layouts());
        Self {
            outside: Box::new(outside),
            connect: Some(Box::new(connect)),
            shown_first: None,
            greetd: None,
            pending: VecDeque::new(),
            conversation: 0,
            held: None,
            asked: false,
            current: 0,
            scene: Scene::Boot,
            step: Step::Name,
            people: Vec::new(),
            who: None,
            typed: Secret::default(),
            name: String::new(),
            shown: false,
            style: Style::Secret,
            question: hale_told::question(""),
            said: Vec::new(),
            failed: false,
            now,
            battery,
            layouts,
            pictures: Default::default(),
        }
    }

    /// Calls `f` once, as soon as the first picture is on the screen.
    pub fn when_shown(mut self, f: impl FnOnce() + 'static) -> Self {
        self.shown_first = Some(Box::new(f));
        self
    }

    /// The keyboard layout in use.
    pub(crate) fn layout(&self) -> Option<&Layout> {
        self.layouts.get(self.current)
    }

    /// PAM is looking at something the person has written.
    pub(crate) fn is_busy(&self) -> bool {
        matches!(self.step, Step::Checking | Step::Starting) || (self.held.is_some() && self.step != Step::Asked)
    }

    /// Whether there is something that Enter would send.
    pub(crate) fn can_submit(&self) -> bool {
        match self.step {
            Step::Name => !self.name.trim().is_empty(),
            Step::Accepted => true,
            Step::Asked => !self.typed.is_empty() || !self.question.password,
            Step::Opening | Step::Stuck => self.held.is_none() && !self.typed.is_empty(),
            Step::Checking | Step::Starting => false,
        }
    }

    fn send(&mut self, request: Request) {
        let about = match request {
            Request::Create(_) | Request::Answer(_) => About::Login,
            Request::Start { .. } => About::Start,
            Request::Cancel => About::Cancel,
        };
        if self.greetd.as_ref().is_some_and(|g| g.send(request).is_ok()) {
            self.pending.push_back((self.conversation, about));
        }
    }

    /// Starts a new conversation about the chosen person. What they have written stays.
    fn begin(&mut self) {
        let Some(who) = self.who.clone() else { return };
        self.conversation += 1;
        self.send(Request::Cancel);
        self.send(Request::Create(who.login));
        self.step = Step::Opening;
        self.asked = false;
        self.style = Style::Secret;
        self.question = hale_told::question("");
    }

    fn choose(&mut self, who: Option<Person>, cx: &mut Cx<Msg>) {
        self.typed = Secret::default();
        self.held = None;
        self.shown = false;
        self.failed = false;
        self.said.clear();
        self.who = who;
        self.scene = Scene::Login;
        if self.who.is_some() {
            self.begin();
        } else {
            self.conversation += 1;
            self.send(Request::Cancel);
            self.step = Step::Name;
        }
        cx.unfocus();
    }

    fn say(&mut self, words: Words, bad: bool) {
        self.said.retain(|s| s.words != words);
        self.said.push(Said { words, bad });
        if self.said.len() > 3 {
            self.said.remove(0);
        }
    }

    fn submit(&mut self, cx: &mut Cx<Msg>) {
        if !self.can_submit() || self.scene != Scene::Login {
            return;
        }
        self.said.clear();
        self.failed = false;
        self.shown = false;
        match self.step {
            Step::Name => {
                let name = self.name.trim().to_owned();
                if is_login(&name) {
                    let known = self.people.iter().find(|p| p.login == name).cloned();
                    self.choose(Some(known.unwrap_or_else(|| Person::named(&name))), cx);
                } else {
                    self.say(t("Bu bir kullanıcı adı değil", "This is not a user name"), true);
                }
            }
            Step::Accepted => self.start(),
            Step::Asked => {
                self.step = Step::Checking;
                let answer = std::mem::take(&mut self.typed);
                self.send(Request::Answer(Some(answer)));
            }
            Step::Opening => self.held = Some(std::mem::take(&mut self.typed)),
            Step::Stuck => {
                self.held = Some(std::mem::take(&mut self.typed));
                self.begin();
            }
            Step::Checking | Step::Starting => {}
        }
        cx.unfocus();
    }

    fn start(&mut self) {
        self.step = Step::Starting;
        self.send(Request::Start { cmd: desktop::command(), env: desktop::environment() });
    }

    fn heard(&mut self, heard: Heard, cx: &mut Cx<Msg>) {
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
                if let Some(who) = &self.who {
                    self.outside.remember(&who.login);
                }
                self.scene = Scene::Leaving(t("Masaüstü açılıyor", "Opening the desktop"));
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

    fn told(&mut self, style: Style, message: &str, cx: &mut Cx<Msg>) {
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

    fn refused(&mut self, trouble: Trouble, description: &str, cx: &mut Cx<Msg>) {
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
    fn stop(&mut self, words: Words) {
        self.held = None;
        self.step = Step::Stuck;
        self.failed = true;
        self.say(words, true);
    }

    fn read_clock(&mut self) {
        self.now = self.outside.now();
        self.battery = self.outside.battery();
    }

    fn tick(&mut self, cx: &mut Cx<Msg>) {
        self.read_clock();
        // At the full minute; and often enough to notice the charger and a sleep.
        let rest = 60.0 - f64::from(self.now.second.min(59));
        cx.after((rest * 1000.0 + 20.0).min(10_000.0), Msg::Tick);
    }

    fn power(&mut self, what: Power, cx: &mut Cx<Msg>) {
        self.typed = Secret::default();
        let (work, sender) = (self.outside.power(what), cx.sender());
        let spawned = std::thread::Builder::new().name("power".into()).spawn(move || {
            sender.send(Msg::PowerDone(what, work()));
        });
        if let Err(e) = spawned {
            eprintln!("cannot ask for {what:?}: {e}");
        }
    }

    fn power_done(&mut self, what: Power, result: Result<(), String>) {
        match (what, result) {
            (Power::Sleep, Ok(())) => self.read_clock(),
            (Power::Restart, Ok(())) => self.scene = Scene::Leaving(t("Yeniden başlatılıyor", "Restarting")),
            (Power::Off, Ok(())) => self.scene = Scene::Leaving(t("Kapatılıyor", "Shutting down")),
            (what, Err(e)) => {
                eprintln!("{what:?} was refused: {e}");
                let words = match what {
                    Power::Sleep => t("Bilgisayar uyutulamadı", "The computer did not go to sleep"),
                    Power::Restart => t(
                        "Yeniden başlatılmadı: başka biri hâlâ oturumda",
                        "Not restarted: somebody else is still logged in",
                    ),
                    Power::Off => {
                        t("Kapatılmadı: başka biri hâlâ oturumda", "Not switched off: somebody else is still logged in")
                    }
                };
                self.say(words, true);
            }
        }
    }
}

impl App for Screen {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        if let Some(connect) = self.connect.take() {
            self.greetd = Some(connect(cx.sender()));
        }
        if let Some(l) = self.layouts.first() {
            cx.set_keyboard(&l.layout, &l.variant);
        }
        self.people = self.outside.people();
        let last = self.outside.last();
        self.who = match last {
            Some(login) => self.people.iter().find(|p| p.login == login).cloned(),
            None => None,
        };
        if self.who.is_none() && self.people.len() == 1 {
            self.who = self.people.first().cloned();
        }
        self.begin();
        self.tick(cx);
        cx.after(HOLD, Msg::Rise);
    }

    fn shown(&mut self, _: &mut Cx<Msg>) {
        if let Some(f) = self.shown_first.take() {
            f();
        }
    }

    fn view(&self, env: &Env) -> Node<Msg> {
        crate::view::view(self, env)
    }

    fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
        match msg {
            Msg::Rise => {
                let several = self.who.is_none() && !self.people.is_empty();
                self.scene = if several { Scene::People } else { Scene::Login };
                cx.unfocus();
            }
            Msg::Tick => self.tick(cx),
            Msg::Heard(heard) => self.heard(heard, cx),
            Msg::Typed(typed) => {
                self.typed = typed;
                if self.failed {
                    self.failed = false;
                    self.said.retain(|s| !s.bad);
                }
            }
            Msg::Named(name) => {
                self.name = name;
                self.said.clear();
            }
            Msg::Submit => self.submit(cx),
            Msg::Show => {
                self.shown = !self.shown;
                cx.unfocus();
            }
            Msg::Layout => {
                self.current = (self.current + 1) % self.layouts.len().max(1);
                if let Some(l) = self.layouts.get(self.current) {
                    cx.set_keyboard(&l.layout, &l.variant);
                }
                cx.unfocus();
            }
            Msg::People => {
                self.people = self.outside.people();
                self.scene = Scene::People;
                // The row of the current person has `autofocus`.
                cx.unfocus();
            }
            Msg::Pick(row) => self.choose(self.people.get(row).cloned(), cx),
            Msg::Back => {
                if self.scene == Scene::People && (self.who.is_some() || self.step == Step::Name) {
                    self.scene = Scene::Login;
                }
                cx.unfocus();
            }
            Msg::Power(what) => self.power(what, cx),
            Msg::PowerDone(what, result) => {
                self.power_done(what, result);
                cx.unfocus();
            }
            Msg::Read(conversation) => {
                if conversation == self.conversation && self.step == Step::Accepted {
                    self.start();
                }
            }
            Msg::Leave => cx.quit(0),
        }
    }

    fn key(&mut self, key: &Key, cx: &mut Cx<Msg>) {
        if key.press == Press::Up {
            return;
        }
        match (&self.scene, key.code) {
            (Scene::People, Code::Escape) => self.update(Msg::Back, cx),
            (Scene::Login, Code::Escape) => {
                self.typed = Secret::default();
                self.said.clear();
                self.failed = false;
                if self.step == Step::Name && !self.people.is_empty() {
                    self.update(Msg::People, cx);
                } else if self.step == Step::Asked && !self.question.password {
                    self.begin();
                }
            }
            _ => {}
        }
    }
}
