use crate::{
    env::Id,
    lang::{Words, t},
    make::{column, row, space, stack},
    node::{Align, FILL, Node},
    parts::{REACH, ROUNDED, ring, text},
    raster::RingState,
    tokens::{Ink, LINE_FOCUS, LINE_REST, MOTION_QUICK},
};

/// Something that is on or off.
pub struct Toggle<M> {
    id: Id,
    label: Words,
    detail: Words,
    on: bool,
    msg: Option<M>,
    flush: bool,
}

/// A switch: a small ring that rests at the left end of its line when off and at the right end when on.
/// The word next to it says the same.
pub fn toggle<M>(id: impl Into<Id>, label: impl Into<Words>, on: bool, msg: M) -> Toggle<M> {
    Toggle { id: id.into(), label: label.into(), detail: Words::default(), on, msg: Some(msg), flush: false }
}

impl<M> Toggle<M> {
    /// A quiet second line.
    pub fn detail(mut self, words: impl Into<Words>) -> Self {
        self.detail = words.into();
        self
    }

    /// For windows: its ground is round and reaches [`REACH`] beyond the words.
    pub fn flush(mut self) -> Self {
        self.flush = true;
        self
    }

    /// Switches it off for good when `false`: it shows its state but cannot be changed.
    pub fn enabled(mut self, enabled: bool) -> Self {
        if !enabled {
            self.msg = None;
        }
        self
    }
}

impl<M: Clone + 'static> From<Toggle<M>> for Node<M> {
    fn from(s: Toggle<M>) -> Self {
        let Toggle { id, label, detail, on, msg, flush } = s;
        let off = msg.is_none();
        crate::pressable(id, msg, move |look| {
            let at = look.env.ease(id.child(1), f32::from(u8::from(on)), f32::from(u8::from(on)), MOTION_QUICK);
            let ink = if off {
                Ink::Text3
            } else if on {
                Ink::Accent
            } else {
                Ink::Text2
            };
            let weight = LINE_REST + (LINE_FOCUS - LINE_REST) * at;
            let knob = ring(RingState::Idle).size(18.0).stroke(LINE_REST + 1.5 * at).ink(ink);
            let mark = stack([
                space()
                    .width(FILL)
                    .height(weight)
                    .back(if on { Ink::Accent } else { Ink::Border })
                    .at(Align::Start, Align::End),
                Node::from(knob).shift(at * 26.0, -weight + 1.0).at(Align::Start, Align::End),
            ])
            .width(44.0)
            .height(24.0);
            let word = if on { t("Açık", "On") } else { t("Kapalı", "Off") };
            let word = text(word).size(15.0).medium().ink(if on { Ink::Text } else { Ink::Text3 });
            let mut words = vec![text(label).size(16.0).medium().ink(if off { Ink::Text3 } else { Ink::Text }).into()];
            if !detail.is_empty() {
                words.push(text(detail).size(14.0).ink(Ink::Text2).into());
            }
            let back = if look.focused {
                Ink::Selection
            } else if look.hovered {
                Ink::Hairline
            } else {
                Ink::Raw(crate::Color::CLEAR)
            };
            row([column(words).gap(2.0).width(FILL), word.into(), mark])
                .gap(16.0)
                .width(FILL)
                .pad_xy(if flush { REACH } else { 20.0 }, 14.0)
                .radius(if flush { ROUNDED } else { 0.0 })
                .back(back)
        })
        .width(FILL)
    }
}
