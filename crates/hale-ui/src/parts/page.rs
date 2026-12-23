use crate::{
    lang::Words,
    make::{column, row, spring, stack},
    node::{Align, FILL, Node},
    parts::Horizon,
    tokens::Ink,
};

/// A whole screen: a quiet line of text at the top, the content, and the horizon at the bottom.
pub struct Page<M> {
    title: Words,
    top: Vec<Node<M>>,
    body: Node<M>,
    horizon: Option<Horizon<M>>,
    back: Option<Ink>,
}

/// A page with this content. The content gets all the space between the top and the horizon.
pub fn page<M>(body: impl Into<Node<M>>) -> Page<M> {
    Page { title: Words::default(), top: Vec::new(), body: body.into(), horizon: None, back: Some(Ink::Sky) }
}

impl<M> Page<M> {
    /// What this is, in the top left corner: `Hale kurulumu`.
    pub fn title(mut self, title: impl Into<Words>) -> Self {
        self.title = title.into();
        self
    }

    /// Something for the top right corner: the time, the language. Can be called several times.
    pub fn top(mut self, node: impl Into<Node<M>>) -> Self {
        self.top.push(node.into());
        self
    }

    /// The line at the bottom.
    pub fn horizon(mut self, horizon: Horizon<M>) -> Self {
        self.horizon = Some(horizon);
        self
    }

    /// No ground of its own: a picture or the desktop is behind it.
    pub fn clear(mut self) -> Self {
        self.back = None;
        self
    }
}

impl<M: Clone + 'static> From<Page<M>> for Node<M> {
    fn from(p: Page<M>) -> Self {
        let Page { title, top, body, horizon, back } = p;
        let page = crate::part(move |look| {
            let env = look.env;
            let mut rows = Vec::new();
            if !title.is_empty() || !top.is_empty() {
                let mut all = vec![crate::heading(title).size(18.0).into(), spring()];
                all.extend(top);
                rows.push(row(all).gap(28.0).items(Align::Baseline).width(FILL));
            }
            rows.push(stack([body]).fill().pad_each(0.0, env.pick(28.0, 64.0), 0.0, env.pick(20.0, 40.0)));
            if let Some(h) = horizon {
                rows.push(Node::from(h));
            }
            let side = env.margin();
            column(rows).fill().pad_each(side, env.pick(28.0, 44.0), side, env.pick(36.0, 72.0))
        });
        match back {
            Some(ink) => page.fill().back(ink),
            None => page.fill(),
        }
    }
}
