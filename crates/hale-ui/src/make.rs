//! How nodes are made: rows, columns, stacks, and the settings every component has.

use crate::{
    env::Id,
    node::{Align, Justify, Kind, Length, Look, Node},
    picture::Picture,
    tokens::Color,
};
use std::rc::Rc;

/// Gives every component the settings of a [`Node`]; calling one turns the component into a node.
pub trait Place<M>: Into<Node<M>> + Sized {
    /// See [`Node::id`].
    fn id(self, id: impl Into<Id>) -> Node<M> {
        self.into().id(id)
    }
    /// See [`Node::width`].
    fn width(self, width: impl Into<Length>) -> Node<M> {
        self.into().width(width)
    }
    /// See [`Node::height`].
    fn height(self, height: impl Into<Length>) -> Node<M> {
        self.into().height(height)
    }
    /// See [`Node::max_width`].
    fn max_width(self, width: f32) -> Node<M> {
        self.into().max_width(width)
    }
    /// See [`Node::pad`].
    fn pad(self, by: f32) -> Node<M> {
        self.into().pad(by)
    }
    /// See [`Node::pad_xy`].
    fn pad_xy(self, x: f32, y: f32) -> Node<M> {
        self.into().pad_xy(x, y)
    }
    /// See [`Node::pad_each`].
    fn pad_each(self, left: f32, top: f32, right: f32, bottom: f32) -> Node<M> {
        self.into().pad_each(left, top, right, bottom)
    }
    /// See [`Node::at`].
    fn at(self, x: Align, y: Align) -> Node<M> {
        self.into().at(x, y)
    }
    /// See [`Node::opacity`].
    fn opacity(self, opacity: f32) -> Node<M> {
        self.into().opacity(opacity)
    }
    /// See [`Node::shift`].
    fn shift(self, x: f32, y: f32) -> Node<M> {
        self.into().shift(x, y)
    }
    /// See [`Node::autofocus`].
    fn autofocus(self) -> Node<M> {
        self.into().autofocus()
    }
    /// The component as a node.
    fn node(self) -> Node<M> {
        self.into()
    }
}

impl<M, T: Into<Node<M>>> Place<M> for T {}

/// Children one below the other.
pub fn column<M>(children: impl IntoIterator<Item = Node<M>>) -> Node<M> {
    let children = children.into_iter().collect();
    Node::new(Kind::Line { children, gap: 0.0, align: Align::Start, justify: Justify::Start, down: true })
}

/// Children side by side.
pub fn row<M>(children: impl IntoIterator<Item = Node<M>>) -> Node<M> {
    let children = children.into_iter().collect();
    Node::new(Kind::Line { children, gap: 0.0, align: Align::Center, justify: Justify::Start, down: false })
}

/// Children on top of each other, the last one in front.
pub fn stack<M>(children: impl IntoIterator<Item = Node<M>>) -> Node<M> {
    Node::new(Kind::Stack(children.into_iter().collect()))
}

/// Nothing, but it can take up space.
pub fn space<M>() -> Node<M> {
    Node::new(Kind::Empty)
}

/// Space that pushes its neighbours apart.
pub fn spring<M>() -> Node<M> {
    Node::new(Kind::Empty).fill()
}

/// A picture; its size is its pixels divided by the scale.
pub fn picture<M>(picture: &Rc<Picture>) -> Node<M> {
    Node::new(Kind::Picture(picture.clone()))
}

/// A strip whose colour changes from left (0) to right (1), for a line that fades out. Give it a size.
pub fn fade<M>(stops: Vec<(f32, Color)>) -> Node<M> {
    Node::new(Kind::Gradient(stops))
}

/// A part of the page that scrolls when it is higher than its place.
pub fn scroll<M>(id: impl Into<Id>, content: impl Into<Node<M>>) -> Node<M> {
    Node::new(Kind::Scroll(Box::new(content.into()))).id(id).fill()
}

/// A part that is built when it is known where it is shown.
pub fn part<M>(build: impl FnOnce(&Look<'_>) -> Node<M> + 'static) -> Node<M> {
    Node::new(Kind::Part(Box::new(build)))
}

/// Anything that can be pressed; `body` draws it for the way it is touched. Without a message it is
/// switched off.
pub fn pressable<M>(id: impl Into<Id>, on: Option<M>, body: impl FnOnce(&Look<'_>) -> Node<M> + 'static) -> Node<M> {
    Node::new(Kind::Press { on, main: false, hold: 0.0, body: Box::new(body) }).id(id)
}

impl<M> Node<M> {
    /// Makes something [`pressable`] the one main action of the page: Enter presses it from anywhere
    /// unless the focused component needs Enter itself.
    pub fn main(mut self) -> Self {
        if let Kind::Press { main, .. } = &mut self.kind {
            *main = true;
        }
        self
    }

    /// Something [`pressable`] has to be held for this many milliseconds.
    /// [`Env::held`](crate::Env::held) tells how far it is.
    pub fn hold(mut self, ms: f32) -> Self {
        if let Kind::Press { hold, .. } = &mut self.kind {
            *hold = ms;
        }
        self
    }

    /// Space between the children of a row or column.
    pub fn gap(mut self, by: f32) -> Self {
        if let Kind::Line { gap, .. } = &mut self.kind {
            *gap = by;
        }
        self
    }

    /// Where the children of a row or column sit across its direction.
    pub fn items(mut self, to: Align) -> Self {
        if let Kind::Line { align, .. } = &mut self.kind {
            *align = to;
        }
        self
    }

    /// How the children of a row or column share its length.
    pub fn justify(mut self, how: Justify) -> Self {
        if let Kind::Line { justify, .. } = &mut self.kind {
            *justify = how;
        }
        self
    }
}

/// Children one below the other: `col![heading(…), text(…)]`.
#[macro_export]
macro_rules! col {
    ($($child:expr),* $(,)?) => { $crate::column([$($crate::Node::from($child)),*]) };
}

/// Children side by side: `row![key_cap("Esc"), text(…)]`.
#[macro_export]
macro_rules! row {
    ($($child:expr),* $(,)?) => { $crate::row([$($crate::Node::from($child)),*]) };
}

/// Children on top of each other: `stack![picture(…), page]`.
#[macro_export]
macro_rules! stack {
    ($($child:expr),* $(,)?) => { $crate::stack([$($crate::Node::from($child)),*]) };
}
