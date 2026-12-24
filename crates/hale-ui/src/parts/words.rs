use crate::{
    lang::Words,
    node::{FILL, Kind, Node, TextSpec},
    text::{Face, TextAlign},
    tokens::{HEADING_LINE, HEADING_SIZES, HEADING_TRACKING, Ink, LINE_HAIRLINE, TEXT_LINE, TEXT_SIZES},
};

/// Text in one size; parts of it can be stronger or coloured.
pub struct Text {
    spec: TextSpec,
    heading: bool,
}

/// Running text, 16 unless said otherwise. It wraps at the width it is given.
pub fn text(words: impl Into<Words>) -> Text {
    let spec = TextSpec {
        spans: vec![(words.into(), None, None)],
        face: Face::Text,
        ink: Ink::Text,
        size: 16.0,
        line: TEXT_LINE,
        tracking: 0.0,
        align: TextAlign::Start,
        lines: u16::MAX,
        figures: false,
    };
    Text { spec, heading: false }
}

/// A heading, 32 unless said otherwise.
pub fn heading(words: impl Into<Words>) -> Text {
    let mut t = text(words);
    t.heading = true;
    t.spec.face = Face::Heading;
    t.spec.size = 32.0;
    t.spec.line = HEADING_LINE;
    t.spec.tracking = HEADING_TRACKING;
    t
}

impl Text {
    /// The size, one of [`TEXT_SIZES`] or, for headings, [`HEADING_SIZES`].
    pub fn size(mut self, size: f32) -> Self {
        let known: &[f32] = if self.heading { &HEADING_SIZES } else { &TEXT_SIZES };
        debug_assert!(known.contains(&size), "{size} is not one of the brand's sizes: {known:?}");
        self.spec.size = size;
        if self.heading {
            self.spec.face = if size > 60.0 { Face::Display } else { Face::Heading };
        }
        self
    }

    /// The colour.
    pub fn ink(mut self, ink: Ink) -> Self {
        self.spec.ink = ink;
        self
    }

    /// Inter 500.
    pub fn medium(self) -> Self {
        self.face(Face::Medium)
    }

    /// Inter 600.
    pub fn strong(self) -> Self {
        self.face(Face::Strong)
    }

    /// JetBrains Mono, for paths and code.
    pub fn mono(self) -> Self {
        self.face(Face::Mono)
    }

    /// Any face.
    pub fn face(mut self, face: Face) -> Self {
        self.spec.face = face;
        self
    }

    /// Makes every figure equally wide, for a number that changes while one looks at it.
    pub fn figures(mut self) -> Self {
        self.spec.figures = true;
        self
    }

    /// Centres the lines when the text is given a width.
    pub fn center(mut self) -> Self {
        self.spec.align = TextAlign::Center;
        self
    }

    /// Ends the lines at the right edge when the text is given a width.
    pub fn end(mut self) -> Self {
        self.spec.align = TextAlign::End;
        self
    }

    /// At most this many lines; the rest is cut and ends in "…".
    pub fn lines(mut self, lines: u16) -> Self {
        self.spec.lines = lines.max(1);
        self
    }

    /// Adds more text in the same look.
    pub fn and(self, words: impl Into<Words>) -> Self {
        self.span(words, None, None)
    }

    /// Adds more text in another face, another colour, or both.
    pub fn span(mut self, words: impl Into<Words>, face: Option<Face>, ink: Option<Ink>) -> Self {
        self.spec.spans.push((words.into(), face, ink));
        self
    }
}

impl<M> From<Text> for Node<M> {
    fn from(t: Text) -> Self {
        Node::new(Kind::Text(t.spec))
    }
}

/// A dividing line across the whole width.
pub fn rule<M>() -> Node<M> {
    crate::space().width(FILL).height(LINE_HAIRLINE).back(Ink::Hairline)
}
