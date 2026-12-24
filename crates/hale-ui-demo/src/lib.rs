//! Every component of hale-ui on a few pages: to look at, and for tests.
//!
//! F1 goes back a page, F2 goes on, F3 changes the colours, F4 the language, F5 the motion, Esc ends.

mod pages;

use hale_ui::prelude::*;

/// What can happen in the gallery.
#[derive(Clone)]
#[allow(missing_docs)]
pub enum Msg {
    Name(String),
    Pass(Secret),
    Reveal,
    Pick(usize),
    Language(usize),
    Tick(usize),
    Switch,
    Sheet(bool),
    Held,
    Next,
    Step,
}

/// The program behind the pages.
pub struct Gallery {
    /// The page on screen, from 0.
    pub page: usize,
    name: String,
    pass: Secret,
    shown: bool,
    disk: usize,
    language: Option<usize>,
    apps: Vec<bool>,
    on: bool,
    sheet: bool,
    held: u32,
    part: f32,
    runs: bool,
    mood: Mood,
    still: bool,
    prompt: bool,
}

/// Number of pages.
pub const PAGES: usize = 5;

impl Gallery {
    /// Opens a page. With `runs`, the progress on it moves by itself.
    pub fn new(page: usize, runs: bool) -> Self {
        Self {
            page: page % PAGES,
            name: "Işıl Çağdaş".into(),
            pass: Secret::new("gizli şifre".into()),
            shown: false,
            disk: 0,
            language: Some(0),
            apps: vec![true, false, true],
            on: true,
            sheet: false,
            held: 0,
            part: 0.42,
            runs,
            mood: Mood::Night,
            still: false,
            prompt: false,
        }
    }

    /// Only a question for the password, with the desktop behind it. Ends with 0 for `hale`, 2 for
    /// anything else and 1 after Esc.
    pub fn prompt() -> Self {
        Self { prompt: true, pass: Secret::default(), ..Self::new(0, false) }
    }

    /// Shows the sheet from the start.
    pub fn with_sheet(mut self) -> Self {
        self.sheet = true;
        self
    }

    /// How often the key was held to the end.
    pub fn held(&self) -> u32 {
        self.held
    }

    /// What is written in the name field.
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl App for Gallery {
    type Msg = Msg;

    fn start(&mut self, cx: &mut Cx<Msg>) {
        if self.runs {
            cx.after(500.0, Msg::Step);
        }
    }

    fn view(&self, env: &Env) -> Node<Msg> {
        match self.page {
            _ if self.prompt => self.question(),
            0 => self.form(env),
            1 => self.lists(env),
            2 => self.work(env),
            3 => self.rings(env),
            _ => self.hold(env),
        }
    }

    fn update(&mut self, msg: Msg, cx: &mut Cx<Msg>) {
        match msg {
            Msg::Name(n) => self.name = n,
            Msg::Pass(p) => self.pass = p,
            Msg::Reveal => self.shown = !self.shown,
            Msg::Pick(i) => self.disk = i,
            Msg::Language(i) => {
                self.language = Some(i);
                if i < 2 {
                    cx.set_lang(if i == 0 { Lang::Tr } else { Lang::En });
                }
            }
            Msg::Tick(i) => self.apps[i] = !self.apps[i],
            Msg::Switch => self.on = !self.on,
            Msg::Sheet(open) => self.sheet = open,
            Msg::Held => self.held += 1,
            Msg::Next if self.prompt => cx.quit(if self.pass.reveal() == "hale" { 0 } else { 2 }),
            Msg::Next => self.page = (self.page + 1) % PAGES,
            Msg::Step => {
                self.part = if self.part >= 1.0 { 0.0 } else { (self.part + 0.01).min(1.0) };
                cx.after(500.0, Msg::Step);
            }
        }
    }

    fn key(&mut self, key: &Key, cx: &mut Cx<Msg>) {
        if key.press != Press::Down {
            return;
        }
        match key.code {
            Code::Escape if self.sheet => self.sheet = false,
            // With Ctrl and Alt it is meant for the approval screen.
            Code::Escape if !key.mods.ctrl && !key.mods.alt => cx.quit(i32::from(self.prompt)),
            Code::F(1) => self.page = (self.page + PAGES - 1) % PAGES,
            Code::F(2) => self.page = (self.page + 1) % PAGES,
            Code::F(3) => {
                self.mood = match self.mood {
                    Mood::Night => Mood::Day,
                    Mood::Day => Mood::Approval,
                    Mood::Approval => Mood::Night,
                };
                cx.set_mood(self.mood);
            }
            Code::F(4) => cx.set_lang(if cx.lang() == Lang::Tr { Lang::En } else { Lang::Tr }),
            Code::F(5) => {
                self.still = !self.still;
                cx.set_still(self.still);
            }
            _ => {}
        }
    }
}
