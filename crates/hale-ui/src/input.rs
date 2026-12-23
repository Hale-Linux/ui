//! What a person does, in one form for every back end.

/// A key by its meaning, after the keyboard layout was applied.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Code {
    /// Return or the Enter of the number pad.
    Enter,
    /// Escape.
    Escape,
    /// Tab; with shift it goes back.
    Tab,
    /// Deletes to the left.
    Backspace,
    /// Deletes to the right.
    Delete,
    /// Arrow left.
    Left,
    /// Arrow right.
    Right,
    /// Arrow up.
    Up,
    /// Arrow down.
    Down,
    /// To the start.
    Home,
    /// To the end.
    End,
    /// One page up.
    PageUp,
    /// One page down.
    PageDown,
    /// The space bar.
    Space,
    /// A function key.
    F(u8),
    /// A letter, a figure, a sign.
    Char(char),
    /// Anything else.
    Other,
}

/// What happened to a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Press {
    /// It went down.
    #[default]
    Down,
    /// It is still down and repeats.
    Repeat,
    /// It came up.
    Up,
}

/// Keys that change the meaning of others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Mods {
    /// Shift is down.
    pub shift: bool,
    /// Control is down.
    pub ctrl: bool,
    /// Alt is down.
    pub alt: bool,
    /// The logo key is down.
    pub logo: bool,
}

/// One key event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// Which key.
    pub code: Code,
    /// What it types, if anything.
    pub text: Option<String>,
    /// What is held with it.
    pub mods: Mods,
    /// Down, up or repeating.
    pub press: Press,
}

impl Key {
    /// A key going down without modifiers.
    pub fn down(code: Code) -> Self {
        let text = match code {
            Code::Char(c) => Some(c.to_string()),
            Code::Space => Some(" ".to_owned()),
            _ => None,
        };
        Self { code, text, mods: Mods::default(), press: Press::Down }
    }

    /// The same key coming up.
    pub fn up(code: Code) -> Self {
        Self { text: None, press: Press::Up, ..Self::down(code) }
    }

    /// The same key with modifiers held.
    pub fn with(self, mods: Mods) -> Self {
        Self { mods, ..self }
    }
}

/// Everything a back end can report. Positions and distances are in logical units.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A key.
    Key(Key),
    /// The pointer is at this place on the given screen.
    Move {
        /// Which screen, by the order they were added.
        screen: usize,
        /// Distance from the left.
        x: f32,
        /// Distance from the top.
        y: f32,
    },
    /// The main button went down (`true`) or up.
    Button(bool),
    /// The wheel or two fingers moved; positive scrolls down.
    Scroll(f32),
    /// The pointer left.
    Leave,
    /// Caps lock was switched.
    Caps(bool),
    /// The keyboard layout in use, in short form: `TR`.
    Layout(String),
    /// Whether there is a keyboard at all.
    Keyboard(bool),
}
