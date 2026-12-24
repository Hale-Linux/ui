//! The pieces a view is made of. A view is a tree of [`Node`]s, rebuilt whenever something changes;
//! the engine works out which pixels are different.

use crate::{
    env::{Env, Id},
    lang::Words,
    picture::Picture,
    raster::{Corners, Icon, RingState},
    secret::Secret,
    text::{Face, TextAlign},
    tokens::{Color, Ink},
};
use std::rc::Rc;

/// How long a side of a node is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Length {
    /// As long as the content.
    #[default]
    Auto,
    /// Exactly this many logical units.
    Fixed(f32),
    /// A share of the free space.
    Fill(f32),
}

impl From<f32> for Length {
    fn from(v: f32) -> Self {
        Length::Fixed(v)
    }
}

/// All the free space there is.
pub const FILL: Length = Length::Fill(1.0);

/// Where something sits in a space larger than itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// Left or top.
    #[default]
    Start,
    /// In the middle.
    Center,
    /// Right or bottom.
    End,
    /// In a row: the first lines of text stand on one line.
    Baseline,
}

/// How children share the space along a row or column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Justify {
    /// Together at the start.
    #[default]
    Start,
    /// Together in the middle.
    Center,
    /// Together at the end.
    End,
    /// Spread out, the first and last at the edges.
    Between,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Edge {
    pub ink: Ink,
    pub width: [f32; 4],
}

/// The looks and place of a node.
#[derive(Clone, Debug)]
pub(crate) struct Style {
    pub width: Length,
    pub height: Length,
    pub max_width: f32,
    pub max_height: f32,
    pub min_width: f32,
    pub min_height: f32,
    pub pad: [f32; 4],
    pub align: Option<Align>,
    pub at: (Align, Align),
    pub back: Option<Ink>,
    pub edge: Option<Edge>,
    pub radius: f32,
    pub corners: Corners,
    pub shadow: f32,
    pub opacity: f32,
    pub shift: (f32, f32),
    pub clip: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            width: Length::Auto,
            height: Length::Auto,
            max_width: f32::INFINITY,
            max_height: f32::INFINITY,
            min_width: 0.0,
            min_height: 0.0,
            pad: [0.0; 4],
            align: None,
            at: (Align::Start, Align::Start),
            back: None,
            edge: None,
            radius: 0.0,
            corners: Corners::ALL,
            shadow: 0.0,
            opacity: 1.0,
            shift: (0.0, 0.0),
            clip: false,
        }
    }
}

/// How a component is touched right now.
pub struct Look<'a> {
    /// The screen it is on.
    pub env: &'a Env,
    /// It has the keyboard focus.
    pub focused: bool,
    /// The pointer is over it.
    pub hovered: bool,
    /// It is being pressed.
    pub pressed: bool,
}

pub(crate) type Build<M> = Box<dyn FnOnce(&Look<'_>) -> Node<M>>;

pub(crate) struct TextSpec {
    pub spans: Vec<(Words, Option<Face>, Option<Ink>)>,
    pub face: Face,
    pub ink: Ink,
    pub size: f32,
    pub line: f32,
    pub tracking: f32,
    pub align: TextAlign,
    pub lines: u16,
    pub figures: bool,
}

pub(crate) enum Value {
    Plain(String),
    Hidden(Secret, bool),
}

pub(crate) struct EditSpec<M> {
    pub value: Value,
    pub placeholder: Words,
    pub size: f32,
    pub limit: usize,
    pub on_input: InputFn<M>,
    pub on_submit: Option<M>,
    /// No caret: nobody is asked to write now.
    pub rests: bool,
}

pub(crate) enum InputFn<M> {
    Plain(Rc<dyn Fn(String) -> M>),
    Hidden(Rc<dyn Fn(Secret) -> M>),
}

impl<M> Clone for InputFn<M> {
    fn clone(&self) -> Self {
        match self {
            InputFn::Plain(f) => InputFn::Plain(f.clone()),
            InputFn::Hidden(f) => InputFn::Hidden(f.clone()),
        }
    }
}

type BuildRow<M> = Box<dyn Fn(usize, &Look<'_>) -> Node<M>>;

pub(crate) struct ListSpec<M> {
    pub len: usize,
    pub row: f32,
    pub selected: Option<usize>,
    pub on_pick: Rc<dyn Fn(usize) -> M>,
    /// Moving the cursor picks at once (single choice) or only Space does (several).
    pub follow: bool,
    pub build: BuildRow<M>,
    /// What to compare typed letters with, to jump to a row.
    pub names: Rc<dyn Fn(usize) -> Words>,
}

pub(crate) enum Kind<M> {
    Empty,
    Line { children: Vec<Node<M>>, gap: f32, align: Align, justify: Justify, down: bool },
    Stack(Vec<Node<M>>),
    Text(TextSpec),
    Ring { state: RingState, size: f32, stroke: f32, ink: Ink },
    Icon { icon: Icon, size: f32, stroke: f32, ink: Ink },
    Gradient(Vec<(f32, Color)>),
    Picture(Rc<Picture>),
    Part(Build<M>),
    Press { on: Option<M>, main: bool, hold: f32, body: Build<M> },
    Pressed { on: Option<M>, main: bool, hold: f32, inner: Box<Node<M>> },
    Edit(EditSpec<M>),
    Scroll(Box<Node<M>>),
    List(ListSpec<M>),
}

/// A piece of a view.
pub struct Node<M> {
    pub(crate) kind: Kind<M>,
    pub(crate) style: Style,
    pub(crate) id: Option<Id>,
    pub(crate) autofocus: bool,
}

impl<M> Node<M> {
    pub(crate) fn new(kind: Kind<M>) -> Self {
        Self { kind, style: Style::default(), id: None, autofocus: false }
    }

    /// Names the node, so that its focus and scroll position survive when the view changes.
    pub fn id(mut self, id: impl Into<Id>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// Takes the focus when nothing else has it.
    pub fn autofocus(mut self) -> Self {
        self.autofocus = true;
        self
    }

    /// Sets the width.
    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.style.width = width.into();
        self
    }

    /// Sets the height.
    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.style.height = height.into();
        self
    }

    /// Takes all the free space in both directions.
    pub fn fill(self) -> Self {
        self.width(FILL).height(FILL)
    }

    /// Never wider than this.
    pub fn max_width(mut self, width: f32) -> Self {
        self.style.max_width = width;
        self
    }

    /// Never higher than this: a [`scroll`](crate::scroll) inside starts to scroll.
    pub fn max_height(mut self, height: f32) -> Self {
        self.style.max_height = height;
        self
    }

    /// Never narrower than this.
    pub fn min_width(mut self, width: f32) -> Self {
        self.style.min_width = width;
        self
    }

    /// Never lower than this.
    pub fn min_height(mut self, height: f32) -> Self {
        self.style.min_height = height;
        self
    }

    /// Free space inside, the same on every side.
    pub fn pad(mut self, by: f32) -> Self {
        self.style.pad = [by; 4];
        self
    }

    /// Free space inside: left and right, then top and bottom.
    pub fn pad_xy(mut self, x: f32, y: f32) -> Self {
        self.style.pad = [x, y, x, y];
        self
    }

    /// Free space inside: left, top, right, bottom.
    pub fn pad_each(mut self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
        self.style.pad = [left, top, right, bottom];
        self
    }

    /// Where it sits across the direction of its row or column.
    pub fn align(mut self, align: Align) -> Self {
        self.style.align = Some(align);
        self
    }

    /// Where it sits in a [`stack!`](crate::stack!).
    pub fn at(mut self, x: Align, y: Align) -> Self {
        self.style.at = (x, y);
        self
    }

    /// A colour behind it.
    pub fn back(mut self, ink: Ink) -> Self {
        self.style.back = Some(ink);
        self
    }

    /// Rounds the corners of its background and edge.
    pub fn radius(mut self, radius: f32) -> Self {
        self.style.radius = radius;
        self
    }

    /// Rounds only the upper corners: for something that stands on a line.
    pub fn round_top(mut self, radius: f32) -> Self {
        self.style.radius = radius;
        self.style.corners = Corners::TOP;
        self
    }

    /// A line around it: left, top, right, bottom.
    pub fn edge(mut self, ink: Ink, width: [f32; 4]) -> Self {
        self.style.edge = Some(Edge { ink, width });
        self
    }

    /// A soft shadow under it. Only windows and sheets have one.
    pub fn shadow(mut self, blur: f32) -> Self {
        self.style.shadow = blur;
        self
    }

    /// Lets what is behind shine through, as one piece. 0 hides it completely.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.style.opacity = opacity;
        self
    }

    /// Moves it without changing the place it takes up.
    pub fn shift(mut self, x: f32, y: f32) -> Self {
        self.style.shift = (x, y);
        self
    }

    /// Cuts off what sticks out.
    pub fn clip(mut self) -> Self {
        self.style.clip = true;
        self
    }

    /// Turns the messages of a part into those of the whole.
    pub fn map<N: 'static>(self, f: impl Fn(M) -> N + Clone + 'static) -> Node<N>
    where
        M: Clone + 'static,
    {
        let Node { kind, style, id, autofocus } = self;
        let many = |all: Vec<Node<M>>, f: &dyn Fn(Node<M>) -> Node<N>| all.into_iter().map(f).collect::<Vec<_>>();
        let g = f.clone();
        let each = move |n: Node<M>| n.map(g.clone());
        let kind = match kind {
            Kind::Empty => Kind::Empty,
            Kind::Line { children, gap, align, justify, down } => {
                Kind::Line { children: many(children, &each), gap, align, justify, down }
            }
            Kind::Stack(children) => Kind::Stack(many(children, &each)),
            Kind::Text(t) => Kind::Text(t),
            Kind::Ring { state, size, stroke, ink } => Kind::Ring { state, size, stroke, ink },
            Kind::Icon { icon, size, stroke, ink } => Kind::Icon { icon, size, stroke, ink },
            Kind::Gradient(g) => Kind::Gradient(g),
            Kind::Picture(p) => Kind::Picture(p),
            Kind::Part(build) => Kind::Part(Box::new(move |l| each(build(l)))),
            Kind::Press { on, main, hold, body } => {
                Kind::Press { on: on.map(f), main, hold, body: Box::new(move |l| each(body(l))) }
            }
            Kind::Pressed { on, main, hold, inner } => {
                Kind::Pressed { on: on.map(f), main, hold, inner: Box::new(each(*inner)) }
            }
            Kind::Edit(e) => Kind::Edit(EditSpec {
                value: e.value,
                placeholder: e.placeholder,
                size: e.size,
                limit: e.limit,
                rests: e.rests,
                on_submit: e.on_submit.map(&f),
                on_input: match e.on_input {
                    InputFn::Plain(i) => InputFn::Plain(Rc::new(move |s| f(i(s)))),
                    InputFn::Hidden(i) => InputFn::Hidden(Rc::new(move |s| f(i(s)))),
                },
            }),
            Kind::Scroll(inner) => Kind::Scroll(Box::new(each(*inner))),
            Kind::List(l) => {
                let (pick, build) = (l.on_pick, l.build);
                Kind::List(ListSpec {
                    len: l.len,
                    row: l.row,
                    selected: l.selected,
                    on_pick: Rc::new(move |i| f(pick(i))),
                    follow: l.follow,
                    build: Box::new(move |i, look| each(build(i, look))),
                    names: l.names,
                })
            }
        };
        Node { kind, style, id, autofocus }
    }
}
