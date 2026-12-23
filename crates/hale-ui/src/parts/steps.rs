use crate::{
    lang::Words,
    make::{column, row, space, stack},
    node::{Align, FILL, Node},
    parts::{ring, text},
    raster::RingState,
    tokens::Ink,
};

/// One line of a step list.
pub struct Step {
    name: Words,
    found: Words,
    state: Option<RingState>,
}

/// A step that is still to come. Give it a state when it is not.
pub fn step(name: impl Into<Words>) -> Step {
    Step { name: name.into(), found: Words::default(), state: None }
}

impl Step {
    /// It is done.
    pub fn done(mut self) -> Self {
        self.state = Some(RingState::Idle);
        self
    }

    /// It is running.
    pub fn working(mut self) -> Self {
        self.state = Some(RingState::Working);
        self
    }

    /// It waits for the person.
    pub fn waiting(mut self) -> Self {
        self.state = Some(RingState::Waiting);
        self
    }

    /// It did not work.
    pub fn failed(mut self) -> Self {
        self.state = Some(RingState::Failed);
        self
    }

    /// What came out of it, or what it is doing.
    pub fn found(mut self, words: impl Into<Words>) -> Self {
        self.found = words.into();
        self
    }
}

/// Steps one below the other: the running one has the ring and stronger text, finished ones step back.
/// `width` is the width of the column with the names.
pub fn steps<M: Clone + 'static>(width: f32, all: impl IntoIterator<Item = Step>) -> Node<M> {
    let lines = all.into_iter().map(|s| {
        let (name, found, mark) = match s.state {
            None => (Ink::Text3, Ink::Text3, None),
            Some(RingState::Idle) => (Ink::Text3, Ink::Text2, None),
            Some(RingState::Failed) => (Ink::Red, Ink::Text2, s.state),
            Some(_) => (Ink::Text, Ink::Text2, s.state),
        };
        let title = text(s.name).size(16.0).ink(name);
        let title = if mark.is_some() { title.medium() } else { title };
        let mark = match mark {
            Some(state) => ring(state).size(20.0).into(),
            None => space(),
        };
        row([
            stack([mark]).width(46.0).align(Align::Center),
            Node::from(title).width(width),
            Node::from(text(s.found).size(16.0).ink(found)).width(FILL),
        ])
        .items(Align::Baseline)
        .width(FILL)
    });
    column(lines).gap(14.0).width(FILL)
}
