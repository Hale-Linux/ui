//! How a component and the box around it become one.

use crate::node::{Kind, Length, Node, Style};

impl Style {
    /// Nothing was asked for that would need a box of its own.
    pub(super) fn is_plain(&self) -> bool {
        let d = Style::default();
        self.width == d.width
            && self.height == d.height
            && self.max_width == d.max_width
            && self.max_height == d.max_height
            && self.min_width == d.min_width
            && self.min_height == d.min_height
            && self.pad == d.pad
            && self.align.is_none()
            && self.at == d.at
            && self.back.is_none()
            && self.edge.is_none()
            && self.opacity == d.opacity
            && self.shift == d.shift
            && !self.clip
    }

    /// Lets a component fill the box that was asked for, or the box take the size it wants.
    pub(super) fn take_up<M>(&mut self, mut inner: Node<M>) -> Node<M> {
        for (outer, own) in [(&mut self.width, &mut inner.style.width), (&mut self.height, &mut inner.style.height)] {
            match (*outer, *own) {
                (Length::Auto, Length::Fill(_)) => *outer = *own,
                (Length::Auto, _) => {}
                _ => *own = Length::Fill(1.0),
            }
        }
        self.align = self.align.or(inner.style.align);
        inner
    }
}

impl<M> Node<M> {
    /// Hands the wish for the focus to the first thing inside that can have it.
    pub(super) fn pass_focus(&mut self) -> bool {
        match &mut self.kind {
            Kind::Line { children, .. } | Kind::Stack(children) => children.iter_mut().any(Node::pass_focus),
            Kind::Part(_) | Kind::Press { .. } | Kind::Pressed { .. } | Kind::Edit(_) | Kind::List(_) => {
                self.autofocus = true;
                true
            }
            Kind::Scroll(inner) => inner.pass_focus(),
            _ => false,
        }
    }
}
