//! What a program has to provide, and what it can ask for.

use crate::{
    env::{Env, Id},
    input::Key,
    lang::{Lang, Tongue},
    mail::Sender,
    node::Node,
    tokens::Mood,
};
use std::sync::Arc;

/// A program with a screen.
///
/// The state lives in the program, [`view`](App::view) turns it into a page and
/// [`update`](App::update) changes it. Nothing else is needed: focus, carets, scrolling, animation and
/// redrawing only what changed are the toolkit's work.
pub trait App {
    /// Everything that can happen.
    type Msg: Clone + 'static;

    /// The page for the current state. Called whenever something changed; it must not have side effects.
    fn view(&self, env: &Env) -> Node<Self::Msg>;

    /// Something happened.
    fn update(&mut self, msg: Self::Msg, cx: &mut Cx<Self::Msg>);

    /// Called once before the first page is shown.
    fn start(&mut self, cx: &mut Cx<Self::Msg>) {
        let _ = cx;
    }

    /// The first picture is on a monitor. Only a display of its own can tell a program this, not a desktop.
    fn shown(&mut self, cx: &mut Cx<Self::Msg>) {
        let _ = cx;
    }

    /// A key that no component wanted: Esc, a shortcut, or a key coming up.
    fn key(&mut self, key: &Key, cx: &mut Cx<Self::Msg>) {
        let _ = (key, cx);
    }
}

pub(crate) enum Command<M> {
    Quit(i32),
    After(f64, M),
    Focus(Option<Id>),
    Lang(Lang),
    Tongue(Option<Arc<Tongue>>),
    Mood(Mood),
    Still(bool),
    Top(Id),
    Back(Request),
}

/// Things only the back end can do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Use this keyboard layout from now on.
    Keyboard {
        /// Layout as xkb knows it: `tr`, `us`.
        layout: String,
        /// Variant, may be empty: `f`.
        variant: String,
    },
    /// Show or hide the pointer.
    Pointer(bool),
}

/// The way a program talks back to the toolkit.
pub struct Cx<M> {
    pub(crate) commands: Vec<Command<M>>,
    sender: Sender<M>,
    now: f64,
    lang: Lang,
    keyboard: bool,
}

impl<M> Cx<M> {
    pub(crate) fn new(sender: Sender<M>, env: &Env) -> Self {
        Self { commands: Vec::new(), sender, now: env.now, lang: env.lang, keyboard: env.keyboard }
    }

    /// Milliseconds since the screen was opened, on a clock that never jumps.
    pub fn now(&self) -> f64 {
        self.now
    }

    /// The language on screen.
    pub fn lang(&self) -> Lang {
        self.lang
    }

    /// Whether anybody can type; see [`Env::keyboard`].
    pub fn keyboard(&self) -> bool {
        self.keyboard
    }

    /// Closes the screen; `code` is what `run` returns.
    pub fn quit(&mut self, code: i32) {
        self.commands.push(Command::Quit(code));
    }

    /// Delivers a message after some milliseconds.
    pub fn after(&mut self, ms: f64, msg: M) {
        self.commands.push(Command::After(self.now + ms, msg));
    }

    /// A handle with which other threads can send messages.
    pub fn sender(&self) -> Sender<M> {
        self.sender.clone()
    }

    /// Gives the keyboard focus to a component.
    pub fn focus(&mut self, id: impl Into<Id>) {
        self.commands.push(Command::Focus(Some(id.into())));
    }

    /// Takes the focus away; the page's `autofocus` component gets it.
    pub fn unfocus(&mut self) {
        self.commands.push(Command::Focus(None));
    }

    /// Changes the language on screen.
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
        self.commands.push(Command::Lang(lang));
    }

    /// Shows the English texts in a third language from now on, or in English again.
    pub fn set_tongue(&mut self, tongue: Option<Arc<Tongue>>) {
        self.commands.push(Command::Tongue(tongue));
    }

    /// Changes the colours.
    pub fn set_mood(&mut self, mood: Mood) {
        self.commands.push(Command::Mood(mood));
    }

    /// Switches motion off (`true`) or on.
    pub fn set_still(&mut self, still: bool) {
        self.commands.push(Command::Still(still));
    }

    /// Scrolls a list or scroll area back to its start, forgetting the cursor.
    pub fn to_top(&mut self, id: impl Into<Id>) {
        self.commands.push(Command::Top(id.into()));
    }

    /// Changes the keyboard layout. On Wayland the desktop owns the layout and this does nothing.
    pub fn set_keyboard(&mut self, layout: &str, variant: &str) {
        let (layout, variant) = (layout.to_owned(), variant.to_owned());
        self.commands.push(Command::Back(Request::Keyboard { layout, variant }));
    }

    /// Shows or hides the pointer.
    pub fn show_pointer(&mut self, show: bool) {
        self.commands.push(Command::Back(Request::Pointer(show)));
    }
}
