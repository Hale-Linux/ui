use crate::{
    lang::Words,
    make::{Place, row, stack},
    node::{Align, FILL, Kind, Node},
    parts::{ring, ring::weight, state_word, text},
    raster::RingState,
    tokens::{Ink, LINE_REST, RING_SMALL_SIZE},
};

/// The line that carries what is active, with the ring resting on it.
pub struct Horizon<M> {
    state: RingState,
    word: Words,
    detail: Words,
    size: f32,
    right: Vec<Node<M>>,
}

/// The horizon with the ring in `state` and the word for it.
pub fn horizon<M>(state: RingState) -> Horizon<M> {
    Horizon { state, word: state_word(state), detail: Words::default(), size: RING_SMALL_SIZE, right: Vec::new() }
}

impl<M> Horizon<M> {
    /// Another word for the state, when there is a better one: `Kuruyor`.
    pub fn word(mut self, word: impl Into<Words>) -> Self {
        self.word = word.into();
        self
    }

    /// A few quiet words after it.
    pub fn detail(mut self, detail: impl Into<Words>) -> Self {
        self.detail = detail.into();
        self
    }

    /// A larger ring.
    pub fn ring_size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// What stands at the right end of the line: links, then the main action. Can be called several times.
    pub fn right(mut self, node: impl Into<Node<M>>) -> Self {
        self.right.push(node.into());
        self
    }
}

impl<M: Clone + 'static> From<Horizon<M>> for Node<M> {
    fn from(h: Horizon<M>) -> Self {
        let Horizon { state, word, detail, size, right } = h;
        crate::part(move |look| {
            let palette = look.env.palette();
            let ink = palette.ring;
            let stops = vec![(0.0, ink.fade(0.92)), (0.34, ink.fade(0.42)), (1.0, ink.fade(0.22))];
            let line = Node::new(Kind::Gradient(stops)).width(FILL).height(LINE_REST);
            let mut words = text(word).size(if size > 48.0 { 22.0 } else { 18.0 }).medium().ink(Ink::Text2);
            if !detail.is_empty() {
                words = words.span("  ", None, None).span(detail, Some(crate::Face::Text), Some(Ink::Text3));
            }
            let words: Node<M> = words.lines(1).into();
            let left = row([
                Node::from(ring(state).size(size).stroke(weight(size))),
                words.pad_each(0.0, 0.0, 0.0, (size - 32.0).max(0.0) * 0.12 + 5.0),
            ]);
            let left = left.gap((size * 0.5).min(24.0)).items(Align::End);
            let right = row(right).gap(28.0).items(Align::End);
            stack([
                line.pad_each(size / 2.0, 0.0, 0.0, 0.0).at(Align::Start, Align::End),
                row([left.width(FILL), right]).gap(24.0).items(Align::End).width(FILL).at(Align::Start, Align::End),
            ])
            .width(FILL)
        })
    }
}

impl<M: Clone + 'static> Horizon<M> {
    /// The horizon as a node.
    pub fn node(self) -> Node<M> {
        Place::node(self)
    }
}
