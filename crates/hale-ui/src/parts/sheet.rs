use crate::{
    env::Id,
    make::column,
    node::{FILL, Node},
    tokens::{Ink, LINE_HAIRLINE, MOTION_NORMAL, RADIUS},
};

/// A surface that stands on the line.
pub struct Sheet<M> {
    id: Id,
    children: Vec<Node<M>>,
    pad: (f32, f32),
    gap: f32,
    floats: bool,
}

/// A sheet with these children one below the other. It rises from the line when it appears.
pub fn sheet<M>(id: impl Into<Id>, children: impl IntoIterator<Item = Node<M>>) -> Sheet<M> {
    Sheet { id: id.into(), children: children.into_iter().collect(), pad: (36.0, 32.0), gap: 16.0, floats: false }
}

impl<M> Sheet<M> {
    /// Space between the edge and the content: left and right, top and bottom.
    pub fn pad(mut self, x: f32, y: f32) -> Self {
        self.pad = (x, y);
        self
    }

    /// Space between the children.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// It stands free, above the desktop: closed at the bottom and with a shadow.
    pub fn floating(mut self) -> Self {
        self.floats = true;
        self
    }
}

impl<M: Clone + 'static> From<Sheet<M>> for Node<M> {
    fn from(s: Sheet<M>) -> Self {
        let Sheet { id, children, pad, gap, floats } = s;
        crate::part(move |look| {
            let up = look.env.ease(id.child(7), 0.0, 1.0, MOTION_NORMAL);
            let line = LINE_HAIRLINE;
            let body = column(children).gap(gap).width(FILL).pad_xy(pad.0, pad.1).back(Ink::Sheet);
            let body = if floats {
                body.radius(RADIUS).edge(Ink::Hairline, [line; 4]).shadow(40.0)
            } else {
                body.round_top(RADIUS).edge(Ink::Hairline, [line, line, line, 0.0])
            };
            body.shift(0.0, (1.0 - up) * 24.0).opacity(up)
        })
    }
}
