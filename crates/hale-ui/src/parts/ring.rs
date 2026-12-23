use crate::{
    lang::{Words, t},
    node::{Kind, Node},
    raster::RingState,
    tokens::{Ink, RING_SMALL_SIZE, RING_SMALL_STROKE},
};

/// The ring on its own. Next to it there is always the word for its state: see [`state_word`].
pub struct Ring {
    state: RingState,
    size: f32,
    stroke: Option<f32>,
    ink: Option<Ink>,
}

/// A ring, 32 wide unless said otherwise.
pub fn ring(state: RingState) -> Ring {
    Ring { state, size: RING_SMALL_SIZE, stroke: None, ink: None }
}

impl Ring {
    /// The outer diameter.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// The weight of the line at rest. Without it, it follows from the size: 1.6 at 20, 2 at 32, 5 at 440.
    pub fn stroke(mut self, stroke: f32) -> Self {
        self.stroke = Some(stroke);
        self
    }

    /// The colour, if it is not the ring's own.
    pub fn ink(mut self, ink: Ink) -> Self {
        self.ink = Some(ink);
        self
    }
}

/// The weight the drafts give a ring of this size.
pub(crate) fn weight(size: f32) -> f32 {
    if size <= RING_SMALL_SIZE {
        (RING_SMALL_STROKE - (RING_SMALL_SIZE - size) / 30.0).max(1.4)
    } else {
        RING_SMALL_STROKE + (size - RING_SMALL_SIZE) * 3.0 / 408.0
    }
}

impl<M> From<Ring> for Node<M> {
    fn from(r: Ring) -> Self {
        let ink = r.ink.unwrap_or(if r.state == RingState::Failed { Ink::Red } else { Ink::Ring });
        Node::new(Kind::Ring { state: r.state, size: r.size, stroke: r.stroke.unwrap_or(weight(r.size)), ink })
    }
}

/// The word that belongs to a state.
pub fn state_word(state: RingState) -> Words {
    match state {
        RingState::Idle => t("Hazır", "Ready"),
        RingState::Working | RingState::Progress(_) => t("Çalışıyor", "Working"),
        RingState::Waiting | RingState::Closing(_) => t("Onayını bekliyor", "Waiting for you"),
        RingState::Failed => t("Olmadı", "Didn’t work"),
    }
}
