use crate::{
    lang::Words,
    make::{row, space},
    node::{FILL, Node},
    parts::text,
    tokens::{Ink, LINE_FOCUS},
};

/// What kind of news a message is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Good to know.
    Plain,
    /// It is done.
    Good,
    /// Needs care.
    Care,
    /// It did not work.
    Bad,
}

impl Tone {
    /// The colour of this tone.
    pub fn ink(self) -> Ink {
        match self {
            Tone::Plain => Ink::Accent,
            Tone::Good => Ink::Green,
            Tone::Care => Ink::Orange,
            Tone::Bad => Ink::Red,
        }
    }
}

/// A short message with a heavy line at its side. An error says what did not happen, why, and what to
/// do next: give the first part as `title`.
pub fn note<M: Clone + 'static>(tone: Tone, title: impl Into<Words>, detail: impl Into<Words>) -> Node<M> {
    let (title, detail) = (title.into(), detail.into());
    let ink = if tone == Tone::Plain { Ink::Text } else { tone.ink() };
    let mut words = text(title).strong().ink(ink);
    if !detail.is_empty() {
        words = words.span(" ", None, None).span(detail, Some(crate::Face::Text), Some(Ink::Text2));
    }
    let bar = space().width(LINE_FOCUS).height(FILL).back(tone.ink());
    crate::stack([bar, row([Node::from(words).width(FILL)]).width(FILL).pad_each(LINE_FOCUS + 14.0, 2.0, 0.0, 2.0)])
        .width(FILL)
}
