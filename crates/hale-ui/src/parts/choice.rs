use crate::{
    env::Id,
    lang::Words,
    make::{column, row, space, stack},
    node::{Align, FILL, Kind, ListSpec, Node},
    parts::{REACH, ROUNDED, press::icon, text},
    raster::Icon,
    tokens::{Ink, LINE_FOCUS, LINE_HAIRLINE, RADIUS},
};
use std::rc::Rc;

/// One row of a list.
#[derive(Clone, Debug, Default)]
pub struct Item {
    title: Words,
    detail: Words,
    right: Words,
    icon: Option<Icon>,
    off: bool,
}

/// A row with this title.
pub fn item(title: impl Into<Words>) -> Item {
    Item { title: title.into(), ..Item::default() }
}

impl Item {
    /// A quiet second line.
    pub fn detail(mut self, words: impl Into<Words>) -> Self {
        self.detail = words.into();
        self
    }

    /// A few words at the right end: a size, a state.
    pub fn right(mut self, words: impl Into<Words>) -> Self {
        self.right = words.into();
        self
    }

    /// A sign in front.
    pub fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// It cannot be chosen; say why in the second line. The message still arrives, so the program has the
    /// last word.
    pub fn off(mut self, off: bool) -> Self {
        self.off = off;
        self
    }
}

/// A list from which one or several rows are chosen.
pub struct Choice<M> {
    id: Id,
    items: Rc<Vec<Item>>,
    chosen: Rc<dyn Fn(usize) -> bool>,
    selected: Option<usize>,
    several: bool,
    on_pick: Rc<dyn Fn(usize) -> M>,
    row: Option<f32>,
    flush: bool,
}

/// A list from which one row is chosen. Moving with the arrows chooses at once; typing the first letters
/// jumps to a row. Long lists scroll and only build the rows that can be seen.
pub fn choice<M>(
    id: impl Into<Id>,
    items: impl Into<Rc<Vec<Item>>>,
    selected: Option<usize>,
    on_pick: impl Fn(usize) -> M + 'static,
) -> Choice<M> {
    let chosen: Rc<dyn Fn(usize) -> bool> = Rc::new(move |i| selected == Some(i));
    Choice {
        id: id.into(),
        items: items.into(),
        chosen,
        selected,
        several: false,
        on_pick: Rc::new(on_pick),
        row: None,
        flush: false,
    }
}

/// A list from which any number of rows is chosen, with Space or a click. `chosen` has one entry per row.
pub fn choices<M>(
    id: impl Into<Id>,
    items: impl Into<Rc<Vec<Item>>>,
    chosen: Vec<bool>,
    on_toggle: impl Fn(usize) -> M + 'static,
) -> Choice<M> {
    let chosen: Rc<dyn Fn(usize) -> bool> = Rc::new(move |i| chosen.get(i).copied().unwrap_or(false));
    Choice {
        id: id.into(),
        items: items.into(),
        chosen,
        selected: None,
        several: true,
        on_pick: Rc::new(on_toggle),
        row: None,
        flush: false,
    }
}

impl<M> Choice<M> {
    /// For windows: a chosen row and one under the pointer have a round ground that reaches [`REACH`] beyond
    /// their words, and the lines between the rows are as wide as the words.
    pub fn flush(mut self) -> Self {
        self.flush = true;
        self
    }

    /// The height of a row, when the usual one (46, or 68 with a second line) does not fit.
    pub fn row_height(mut self, height: f32) -> Self {
        self.row = Some(height);
        self
    }
}

impl<M: Clone + 'static> From<Choice<M>> for Node<M> {
    fn from(c: Choice<M>) -> Self {
        let Choice { id, items, chosen, selected, several, on_pick, row, flush } = c;
        let two = items.iter().any(|i| !i.detail.is_empty());
        let names = items.clone();
        let len = items.len();
        let spec = ListSpec {
            len,
            row: row.unwrap_or(if two { 68.0 } else { 46.0 }),
            selected,
            on_pick,
            follow: !several,
            names: Rc::new(move |i| names[i].title.clone()),
            build: Box::new(move |i, look| line(&items[i], chosen(i), several, (i + 1 < len, flush), look)),
        };
        Node::new(Kind::List(spec)).id(id).width(FILL)
    }
}

fn line<M: Clone + 'static>(
    item: &Item,
    chosen: bool,
    several: bool,
    (more, flush): (bool, bool),
    look: &crate::Look<'_>,
) -> Node<M> {
    let ink = if item.off { Ink::Text3 } else { Ink::Text };
    let title = text(&item.title).size(16.0).lines(1).ink(ink);
    let title = if chosen { title.strong() } else { title.medium() };
    let mut words = vec![title.into()];
    if !item.detail.is_empty() {
        words.push(text(&item.detail).size(14.0).lines(1).ink(if item.off { Ink::Text3 } else { Ink::Text2 }).into());
    }
    let mut parts: Vec<Node<M>> = Vec::new();
    if several {
        let mut box_ = space().width(20.0).height(20.0).radius(RADIUS);
        if chosen {
            box_ = stack([icon(Icon::Check, 16.0, 2.2, Ink::OnAccent).at(Align::Center, Align::Center)]);
            box_ = box_.width(20.0).height(20.0).radius(RADIUS).back(Ink::Accent);
        } else {
            box_ = box_.edge(if item.off { Ink::Hairline } else { Ink::Border }, [1.5; 4]);
        }
        parts.push(box_);
    }
    if let Some(i) = item.icon {
        parts.push(icon(i, 24.0, 1.5, if item.off { Ink::Text3 } else { Ink::Text2 }));
    }
    parts.push(column(words).gap(2.0).width(FILL));
    if !item.right.is_empty() {
        parts.push(text(&item.right).size(15.0).lines(1).ink(Ink::Text2).into());
    }
    let back = if look.focused {
        Ink::Selection
    } else if look.hovered {
        Ink::Hairline
    } else {
        Ink::Raw(crate::Color::CLEAR)
    };
    if flush {
        let back = if chosen && !several { Ink::Selection } else { back };
        let mut layers = vec![
            stack([space().fill().back(back).radius(ROUNDED)]).fill().pad_each(0.0, 0.0, 0.0, LINE_HAIRLINE),
            row(parts).gap(16.0).fill().pad_xy(REACH, 0.0),
        ];
        if more {
            let line = space().width(FILL).height(LINE_HAIRLINE).back(Ink::Hairline);
            layers.push(stack([line]).width(FILL).pad_xy(REACH, 0.0).at(Align::Start, Align::End));
        }
        return stack(layers).fill();
    }
    let mut layers = vec![row(parts).gap(16.0).fill().pad_xy(20.0, 0.0)];
    if more {
        layers.push(space().width(FILL).height(LINE_HAIRLINE).back(Ink::Hairline).at(Align::Start, Align::End));
    }
    if chosen && !several {
        layers.push(space().width(LINE_FOCUS).height(FILL).back(Ink::Accent));
    }
    stack(layers).fill().back(back)
}
