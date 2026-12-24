//! A password window in a world made up for the tests.
#![allow(dead_code)]

use hale_auth::{
    asker::Asker,
    helper::Heard,
    order::{Order, Outcome},
    window::{Msg, Person, Window},
};
use hale_ui::{Lang, Mood, Options, Secret, headless::Stage, same};
use std::{cell::RefCell, rc::Rc, sync::mpsc};

pub type Size = (u32, u32, f32);

pub fn order(action: &str) -> Order {
    Order {
        action: action.into(),
        message: "Authentication is required to do this.".into(),
        details: Vec::new(),
        cookie: "1-cookie".into(),
        people: vec![1000],
        waiting: 0,
    }
}

pub fn person(login: &str, name: &str, me: bool) -> Person {
    Person { login: login.into(), name: name.into(), me }
}

pub fn admins() -> Vec<Person> {
    vec![person("zeynep", "Zeynep Işık", false), person("cinar", "Çınar Yıldız", false)]
}

pub fn systemctl() -> Asker {
    let command = "systemctl restart cups.service".into();
    Asker { name: same("systemctl"), within: Some(same("Alacritty")), command, pid: 4242 }
}

#[derive(Default)]
struct Log {
    /// For whom a conversation was started.
    talks: Vec<String>,
    /// What was answered in it.
    answers: Vec<mpsc::Receiver<Secret>>,
    told: Vec<Outcome>,
}

pub struct Prompt {
    pub stage: Stage<Window>,
    log: Rc<RefCell<Log>>,
}

impl Prompt {
    /// Asked by a command in a terminal, for the password of the person who sits here.
    pub fn new(lang: Lang, size: Size, order: Order) -> Self {
        Self::with(lang, size, order, vec![person("deniz", "Deniz Kaya", true)], Some(systemctl()), true)
    }

    /// polkit's helper cannot be started.
    pub fn without_helper(lang: Lang, size: Size, order: Order) -> Self {
        Self::with(lang, size, order, vec![person("deniz", "Deniz Kaya", true)], None, false)
    }

    pub fn with(
        lang: Lang,
        size: Size,
        order: Order,
        people: Vec<Person>,
        asker: Option<Asker>,
        helper: bool,
    ) -> Self {
        Self::colored(lang, Mood::Night, size, order, people, asker, helper)
    }

    pub fn colored(
        lang: Lang,
        mood: Mood,
        (w, h, scale): Size,
        order: Order,
        people: Vec<Person>,
        asker: Option<Asker>,
        helper: bool,
    ) -> Self {
        let log = Rc::new(RefCell::new(Log::default()));
        let (ours, told) = (log.clone(), log.clone());
        let talk = move |person: &Person, _: u32, _| {
            let mut log = ours.borrow_mut();
            log.talks.push(person.login.clone());
            let (send, receive) = mpsc::channel();
            log.answers.push(receive);
            helper.then_some(send)
        };
        let tell = move |outcome| told.borrow_mut().told.push(outcome);
        let window = Window::new(&order, asker.as_ref(), people, Box::new(talk), tell);
        let mut stage = Stage::new(window, w, h, scale, Options { lang, mood, still: false });
        stage.advance(300.0);
        Self { stage, log }
    }

    /// The helper says something in the present conversation.
    pub fn hear(&mut self, heard: Heard) {
        let number = self.log.borrow().talks.len() as u32;
        self.stage.engine().send(Msg::Heard(number, heard));
        self.stage.advance(20.0);
    }

    pub fn asks(&mut self, words: &str) {
        self.hear(Heard::Asks { words: words.into(), visible: false });
    }

    pub fn taken_back(&mut self) {
        self.stage.engine().send(Msg::TakenBack);
        self.stage.advance(20.0);
    }

    pub fn waiting(&mut self, n: usize) {
        self.stage.engine().send(Msg::Waiting(n));
        self.stage.advance(20.0);
    }

    pub fn talks(&self) -> Vec<String> {
        self.log.borrow().talks.clone()
    }

    /// Everything that was answered since the last time.
    pub fn answers(&self) -> Vec<String> {
        let log = self.log.borrow();
        log.answers.iter().flat_map(|a| a.try_iter()).map(|s| s.reveal().to_owned()).collect()
    }

    pub fn told(&self) -> Vec<Outcome> {
        self.log.borrow().told.clone()
    }
}
