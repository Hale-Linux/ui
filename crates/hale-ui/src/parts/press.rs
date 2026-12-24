use crate::{
    env::Id,
    lang::Words,
    make::{column, row, space, stack},
    node::{Align, FILL, Kind, Node},
    parts::{ROUNDED, text},
    raster::Icon,
    text::Face,
    tokens::{Ink, LINE_FOCUS, LINE_REST, RADIUS},
};

/// A sign of `size`, drawn with a line `stroke` wide: 24 and 1.5 are the usual values.
pub fn icon<M>(icon: Icon, size: f32, stroke: f32, ink: Ink) -> Node<M> {
    Node::new(Kind::Icon { icon, size, stroke, ink })
}

impl<M> From<Icon> for Node<M> {
    /// A sign in 24 with the desktop's 1.5 line.
    fn from(i: Icon) -> Self {
        icon(i, 24.0, 1.5, Ink::Text2)
    }
}

/// Coloured text that can be clicked.
pub struct Link<M> {
    id: Id,
    words: Words,
    on: Option<M>,
    size: f32,
    icon: Option<Icon>,
    framed: bool,
}

/// Coloured text that does something. It has no box around it unless it is [`framed`](Link::framed).
pub fn link<M>(words: impl Into<Words>, on: M) -> Link<M> {
    let words = words.into();
    Link { id: Id::new(&format!("link {}", words.tr)), words, on: Some(on), size: 16.0, icon: None, framed: false }
}

impl<M> Link<M> {
    /// Names it; needed when two links on a page read the same.
    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = id.into();
        self
    }

    /// The size of the text.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    /// A sign in front of the text.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A quiet button with a frame, for windows: it stands beside the filled one that is
    /// [`whole`](Action::whole). Below a size of 16 it is a small one.
    pub fn framed(mut self) -> Self {
        self.framed = true;
        self
    }

    /// Switches it off when `false`; it stays readable but quiet.
    pub fn enabled(mut self, enabled: bool) -> Self {
        if !enabled {
            self.on = None;
        }
        self
    }
}

impl<M: 'static> From<Link<M>> for Node<M> {
    fn from(l: Link<M>) -> Self {
        let Link { id, words, on, size, icon: sign, framed } = l;
        let off = on.is_none();
        if framed {
            return crate::pressable(id, on, move |look| frame(look, words, size, sign, off));
        }
        crate::pressable(id, on, move |look| {
            let ink = if off {
                Ink::Text3
            } else if look.hovered {
                Ink::Text
            } else {
                Ink::AccentText
            };
            let mut parts = Vec::new();
            if let Some(i) = sign {
                parts.push(icon(i, size + 4.0, 1.5, ink));
            }
            parts.push(text(words).size(size).medium().ink(ink).into());
            let line = if look.focused { Ink::Accent } else { Ink::Raw(crate::Color::CLEAR) };
            stack([
                row(parts).gap(8.0).pad_each(0.0, 4.0, 0.0, 6.0),
                space().width(FILL).height(LINE_REST).back(line).at(Align::Start, Align::End),
            ])
        })
    }
}

/// How high buttons are in a window.
const HIGH: f32 = 40.0;

fn frame<M>(look: &crate::Look<'_>, words: Words, size: f32, sign: Option<Icon>, off: bool) -> Node<M> {
    let ink = if off { Ink::Text3 } else { Ink::Text };
    let mut parts = Vec::new();
    if let Some(i) = sign {
        parts.push(icon(i, size + 4.0, 1.5, ink));
    }
    parts.push(text(words).size(size).medium().lines(1).ink(ink).into());
    let (high, side) = if size < 16.0 { (32.0, 12.0) } else { (HIGH, 18.0) };
    let (edge, weight) = match (look.focused, off) {
        (true, _) => (Ink::Accent, 2.0),
        (_, true) => (Ink::Hairline, 1.0),
        _ => (Ink::Border, 1.0),
    };
    let back = match (off, look.pressed, look.hovered) {
        (true, ..) => Ink::Raw(crate::Color::CLEAR),
        (_, true, _) => Ink::Selection,
        (_, _, true) => Ink::Hairline,
        _ => Ink::Raw(crate::Color::CLEAR),
    };
    row(parts).gap(8.0).height(high).pad_xy(side, 0.0).back(back).edge(edge, [weight; 4]).radius(ROUNDED)
}

/// The one main action of a page.
pub struct Action<M> {
    id: Id,
    words: Words,
    on: Option<M>,
    hold: f32,
    icon: Option<Icon>,
    whole: bool,
}

/// The main action: a filled block that stands on the line. Enter presses it from anywhere on the page
/// unless the focused component needs Enter itself.
pub fn action<M>(words: impl Into<Words>, on: M) -> Action<M> {
    Action { id: Id::new("action"), words: words.into(), on: Some(on), hold: 0.0, icon: None, whole: false }
}

impl<M> Action<M> {
    /// Names it. The name is also what [`Env::held`](crate::Env::held) asks for.
    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = id.into();
        self
    }

    /// Switches it off when `false`.
    pub fn enabled(mut self, enabled: bool) -> Self {
        if !enabled {
            self.on = None;
        }
        self
    }

    /// The key or button has to be held this many milliseconds.
    pub fn hold(mut self, ms: f32) -> Self {
        self.hold = ms;
        self
    }

    /// A button of its own for windows, round on all sides, instead of a block that stands on the line.
    pub fn whole(mut self) -> Self {
        self.whole = true;
        self
    }

    /// A sign behind the words.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
}

impl<M: 'static> From<Action<M>> for Node<M> {
    fn from(a: Action<M>) -> Self {
        let Action { id, words, on, hold, icon: sign, whole } = a;
        let off = on.is_none();
        let body = move |look: &crate::Look<'_>| {
            let palette = look.env.palette();
            let (back, ink) = if off {
                (Ink::Raised, Ink::Text3)
            } else if look.pressed || look.hovered {
                (Ink::Raw(palette.action.mix(palette.accent, if look.pressed { 0.35 } else { 0.16 })), Ink::OnAction)
            } else {
                (Ink::Action, Ink::OnAction)
            };
            let label = text(words).size(if whole { 16.0 } else { 18.0 }).strong().ink(ink);
            let mut parts: Vec<Node<M>> = vec![if whole { label.lines(1) } else { label }.into()];
            if let Some(i) = sign {
                parts.push(icon(i, if whole { 18.0 } else { 22.0 }, 2.0, ink));
            }
            if whole {
                let block = row(parts).gap(8.0).height(HIGH).pad_xy(20.0, 0.0).back(back).radius(ROUNDED);
                // In a bright design the ground of a button that is off is nearly that of the window.
                let block = if off { block.edge(Ink::Hairline, [1.0; 4]) } else { block };
                let inner = if look.focused { ink } else { Ink::Raw(crate::Color::CLEAR) };
                let line = space().fill().edge(inner, [1.5; 4]).radius(RADIUS);
                return stack([block, stack([line]).fill().pad(3.0)]);
            }
            let block =
                row(parts).gap(12.0).height(look.env.pick(48.0, 54.0)).pad_xy(28.0, 0.0).back(back).round_top(RADIUS);
            let weight = if look.focused { LINE_FOCUS } else { 0.0 };
            stack([block, space().width(FILL).height(weight).back(Ink::Accent).at(Align::Start, Align::End)])
        };
        Node::new(Kind::Press { on, main: true, hold, body: Box::new(body) }).id(id)
    }
}

/// The picture of a key on the keyboard. It is never something to click.
pub struct KeyCap {
    words: Words,
    size: u8,
    icon: Option<Icon>,
    ink: Ink,
    down: bool,
}

/// A key: `key_cap("Esc")`.
pub fn key_cap(words: impl Into<Words>) -> KeyCap {
    KeyCap { words: words.into(), size: 0, icon: None, ink: Ink::Border, down: false }
}

impl KeyCap {
    /// Larger, for a page that is about one or two keys.
    pub fn medium(mut self) -> Self {
        self.size = 1;
        self
    }

    /// As large as it gets, for the one key that matters.
    pub fn large(mut self) -> Self {
        self.size = 2;
        self
    }

    /// The sign printed on the key.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The colour of its edge.
    pub fn ink(mut self, ink: Ink) -> Self {
        self.ink = ink;
        self
    }

    /// Shows it pushed down, while a finger is on the real one.
    pub fn pressed(mut self, down: bool) -> Self {
        self.down = down;
        self
    }
}

impl<M> From<KeyCap> for Node<M> {
    fn from(k: KeyCap) -> Self {
        let (height, pad, edge, deep) =
            [(32.0, 9.0, 1.0, 3.0), (54.0, 20.0, 1.5, 5.0), (108.0, 28.0, 3.0, 9.0)][usize::from(k.size)];
        let label: Node<M> = match k.size {
            0 => text(k.words).size(14.0).medium().into(),
            1 => text(k.words).size(18.0).medium().into(),
            _ => crate::heading(k.words).size(32.0).face(Face::Heading).into(),
        };
        let mut parts = vec![label];
        if let Some(i) = k.icon {
            let (size, stroke) = [(16.0, 1.5), (22.0, 1.8), (38.0, 2.6)][usize::from(k.size)];
            parts.push(icon(i, size, stroke, Ink::Text));
        }
        let gap = [6.0, 10.0, 56.0][usize::from(k.size)];
        let inner = column([row(parts).gap(gap)]).justify(crate::Justify::Center).items(Align::Center);
        let sunk = if k.down { deep - edge - 1.0 } else { 0.0 };
        let cap = inner
            .height(height - sunk)
            .min_width(height)
            .pad_each(pad, 0.0, pad, deep - edge - sunk)
            .edge(k.ink, [edge, edge, edge, deep - sunk])
            .radius(RADIUS);
        if k.down { stack([cap]).pad_each(0.0, sunk, 0.0, 0.0) } else { cap }
    }
}
