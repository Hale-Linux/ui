//! A login screen in a world made up for the tests.
#![allow(dead_code)]

use hale_greeter::{
    people::Person,
    screen::{Msg, Screen},
    system::{Battery, Layout, Moment, Outside, Power},
    wire::{Reply, Request, Style, Trouble},
};
use hale_ui::{Lang, Mood, Options, Portrait, headless::Stage};
use std::{cell::RefCell, rc::Rc, sync::mpsc};

pub struct World {
    pub people: Vec<Person>,
    pub last: Option<String>,
    pub now: Moment,
    pub battery: Option<Battery>,
    pub remembered: Option<String>,
    pub mood: Mood,
    pub powered: Vec<Power>,
    pub refuses: bool,
    /// Whose picture is there, and the file.
    pub face: Option<(String, Vec<u8>)>,
}

struct Fake(Rc<RefCell<World>>);

impl Outside for Fake {
    fn people(&self) -> Vec<Person> {
        self.0.borrow().people.clone()
    }
    fn last(&self) -> Option<String> {
        self.0.borrow().last.clone()
    }
    fn remember(&self, login: &str) {
        self.0.borrow_mut().remembered = Some(login.to_owned());
    }
    fn mood(&self, _: &str) -> Mood {
        self.0.borrow().mood
    }

    fn portrait(&self, login: &str) -> Box<dyn FnOnce() -> Option<Portrait> + Send> {
        let face = self.0.borrow().face.clone().filter(|f| f.0 == login);
        Box::new(move || Portrait::decode(&face?.1))
    }
    fn now(&self) -> Moment {
        self.0.borrow().now
    }
    fn battery(&self) -> Option<Battery> {
        self.0.borrow().battery
    }
    fn layouts(&self) -> Vec<Layout> {
        vec![Layout::new("tr", ""), Layout::new("tr", "f"), Layout::new("us", "")]
    }
    fn power(&self, what: Power) -> Box<dyn FnOnce() -> Result<(), String> + Send> {
        let mut world = self.0.borrow_mut();
        world.powered.push(what);
        let refuses = world.refuses;
        Box::new(move || if refuses { Err("refused".into()) } else { Ok(()) })
    }
}

pub fn person(login: &str, name: &str) -> Person {
    Person { login: login.into(), name: name.into() }
}

pub fn family() -> Vec<Person> {
    vec![person("cinar", "Çınar Yıldız"), person("deniz", "Deniz Kaya"), person("isik", "Işıl Şahin")]
}

pub struct Login {
    pub stage: Stage<Screen>,
    pub world: Rc<RefCell<World>>,
    asked: Rc<RefCell<Option<mpsc::Receiver<Request>>>>,
}

pub type Size = (u32, u32, f32);

impl Login {
    /// The last person was Deniz, who has a password.
    pub fn new(lang: Lang, size: Size) -> Self {
        Self::with(lang, size, family(), Some("deniz"))
    }

    pub fn with(lang: Lang, (w, h, scale): Size, people: Vec<Person>, last: Option<&str>) -> Self {
        let world = Rc::new(RefCell::new(World {
            people,
            last: last.map(str::to_owned),
            now: Moment { hour: 8, minute: 42, second: 0, day: 24, month: 12, weekday: 4 },
            battery: Some(Battery { percent: 76, plugged: false }),
            remembered: None,
            mood: Mood::Night,
            powered: Vec::new(),
            refuses: false,
            face: None,
        }));
        let asked = Rc::new(RefCell::new(None));
        let ours = asked.clone();
        let connect = move |_| {
            let (send, receive) = mpsc::channel();
            *ours.borrow_mut() = Some(receive);
            send
        };
        let options = Options { lang, mood: Mood::Night, still: false };
        let stage = Stage::new(Screen::new(Fake(world.clone()), connect), w, h, scale, options);
        Self { stage, world, asked }
    }

    /// What greetd was asked since the last time.
    pub fn requests(&self) -> Vec<Request> {
        self.asked.borrow().as_ref().map(|r| r.try_iter().collect()).unwrap_or_default()
    }

    pub fn say(&mut self, reply: Reply) {
        self.stage.engine().send(Msg::Heard(Ok(reply)));
        self.stage.advance(20.0);
    }

    pub fn ask(&mut self, style: Style, words: &str) {
        self.say(Reply::AuthMessage { auth_message_type: style, auth_message: words.into() });
    }

    pub fn refuse(&mut self) {
        let description = "pam_authenticate: AUTH_ERR".into();
        self.say(Reply::Error { error_type: Trouble::AuthError, description });
    }

    /// The replies to a cancel and a new login that asks for the password.
    pub fn open(&mut self) {
        self.requests();
        self.say(Reply::Success);
        self.ask(Style::Secret, "Password: ");
    }

    /// Lets time pass, as the display would: frame by frame.
    pub fn pass(&mut self, ms: f64) {
        self.stage.advance(ms);
    }

    /// Deniz has this picture, as if it had been there from the start.
    pub fn face(&mut self, file: &[u8]) {
        let face = Portrait::decode(file);
        self.stage.engine().send(Msg::Face("deniz".into(), face));
        self.stage.advance(300.0);
    }

    /// Everything has arrived and PAM waits for the password.
    pub fn ready(&mut self) {
        self.open();
        self.pass(700.0);
    }
}
