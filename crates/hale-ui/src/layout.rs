//! Gives every node its size and place. One pass, sizes flow up and free space flows down.

use crate::{
    env::{Env, Id},
    node::{Align, EditSpec, Justify, Kind, Length, ListSpec, Look, Node, Style, TextSpec, Value},
    picture::Picture,
    raster::{Icon, RingState},
    scene::Studio,
    text::{Face, Shaped, TextKey},
    tokens::{Color, Ink, TEXT_LINE},
    ui::{ListState, Ui},
};
use std::rc::Rc;

/// A node with its size; children carry their offset.
pub(crate) struct Laid<M> {
    pub w: f32,
    pub h: f32,
    pub baseline: Option<f32>,
    pub style: Style,
    pub id: Id,
    pub autofocus: bool,
    pub body: Body<M>,
}

pub(crate) enum Body<M> {
    Empty,
    Many(Vec<(f32, f32, Laid<M>)>),
    Text(Rc<Shaped>),
    Ring { state: RingState, stroke: f32, ink: Ink },
    Icon { icon: Icon, stroke: f32, ink: Ink },
    Gradient(Vec<(f32, Color)>),
    Picture(Rc<Picture>),
    Pressed { on: Option<M>, main: bool, hold: f32, inner: Box<Laid<M>> },
    Edit { spec: EditSpec<M>, text: Rc<Shaped>, hint: bool },
    Scroll { inner: Box<Laid<M>>, offset: f32 },
    List { spec: ListSpec<M>, rows: Vec<(usize, Laid<M>)>, state: ListState },
}

/// How much room there is, and whether a side has to be used up.
#[derive(Clone, Copy)]
pub(crate) struct Room {
    pub w: f32,
    pub h: f32,
    pub exact_w: bool,
    pub exact_h: bool,
}

impl Room {
    pub fn exact(w: f32, h: f32) -> Self {
        Self { w, h, exact_w: true, exact_h: true }
    }

    fn loose(w: f32, h: f32) -> Self {
        Self { w: w.max(0.0), h: h.max(0.0), exact_w: false, exact_h: false }
    }
}

pub(crate) struct Layouter<'a> {
    pub env: &'a Env,
    pub studio: &'a mut Studio,
    pub ui: &'a Ui,
}

const HIDDEN: &str = "•";

impl Layouter<'_> {
    fn look(&self, id: Id) -> Look<'_> {
        Look {
            env: self.env,
            focused: self.env.focus == Some(id) && self.ui.keys,
            hovered: self.env.hover == Some(id),
            pressed: self.env.down == Some(id),
        }
    }

    /// Builds parts and pressable bodies, so that their parent sees how much room they want.
    fn expand<M: Clone + 'static>(&self, mut node: Node<M>, path: Id) -> Node<M> {
        loop {
            let id = node.id.unwrap_or(path);
            match node.kind {
                Kind::Part(build) => {
                    let mut inner = build(&self.look(id));
                    if node.autofocus {
                        inner.pass_focus();
                    }
                    if node.style.is_plain() {
                        inner.id = inner.id.or(node.id);
                        node = inner;
                        continue;
                    }
                    let mut style = node.style;
                    let inner = self.expand(inner, id.child(0));
                    let inner = style.take_up(inner);
                    return Node { kind: Kind::Stack(vec![inner]), style, id: node.id, autofocus: false };
                }
                Kind::Press { on, main, hold, body } => {
                    let mut style = node.style;
                    let inner = self.expand(body(&self.look(id)), id.child(0));
                    let inner = style.take_up(inner);
                    let kind = Kind::Pressed { on, main, hold, inner: Box::new(inner) };
                    return Node { kind, style, id: Some(id), autofocus: node.autofocus };
                }
                _ => return node,
            }
        }
    }

    pub fn node<M: Clone + 'static>(&mut self, node: Node<M>, room: Room, path: Id) -> Laid<M> {
        let Node { kind, style, id, autofocus } = self.expand(node, path);
        let id = id.unwrap_or(path);
        let side = |length: Length, room: f32, exact: bool, most: f32| match length {
            _ if exact => Some(room),
            Length::Fixed(v) => Some(v.min(most)),
            Length::Fill(_) if room.is_finite() => Some(room.min(most)),
            _ => None,
        };
        let w = side(style.width, room.w, room.exact_w, style.max_width);
        let h = side(style.height, room.h, room.exact_h, f32::INFINITY);
        let (px, py) = (style.pad[0] + style.pad[2], style.pad[1] + style.pad[3]);
        let inner = Room {
            w: (w.unwrap_or(room.w.min(style.max_width)) - px).max(0.0),
            h: (h.unwrap_or(room.h) - py).max(0.0),
            exact_w: w.is_some(),
            exact_h: h.is_some(),
        };
        let (cw, ch, baseline, body) = self.body(kind, inner, id);
        Laid {
            w: w.unwrap_or(cw + px).max(style.min_width),
            h: h.unwrap_or(ch + py).max(style.min_height),
            baseline: baseline.map(|b| b + style.pad[1]),
            style,
            id,
            autofocus,
            body,
        }
    }

    fn body<M: Clone + 'static>(&mut self, kind: Kind<M>, room: Room, id: Id) -> (f32, f32, Option<f32>, Body<M>) {
        let or = |exact: bool, room: f32, own: f32| if exact { room } else { own };
        match kind {
            Kind::Empty => (0.0, 0.0, None, Body::Empty),
            Kind::Line { children, gap, align, justify, down: true } => {
                self.down(children, gap, align, justify, room, id)
            }
            Kind::Line { children, gap, align, justify, down: false } => {
                self.across(children, gap, align, justify, room, id)
            }
            Kind::Stack(children) => self.stack(children, room, id),
            Kind::Text(spec) => {
                let text = self.text(&spec, room);
                let (w, h) = (text.width / self.env.scale, text.height / self.env.scale);
                (w, h, Some(text.baseline / self.env.scale), Body::Text(text))
            }
            Kind::Ring { state, size, stroke, ink } => (size, size, None, Body::Ring { state, stroke, ink }),
            Kind::Icon { icon, size, stroke, ink } => (size, size, None, Body::Icon { icon, stroke, ink }),
            Kind::Gradient(stops) => (0.0, 0.0, None, Body::Gradient(stops)),
            Kind::Picture(p) => {
                let (w, h) = (p.width() as f32 / self.env.scale, p.height() as f32 / self.env.scale);
                (w, h, None, Body::Picture(p))
            }
            Kind::Pressed { on, main, hold, inner } => {
                let inner = self.node(*inner, room, id.child(0));
                (inner.w, inner.h, inner.baseline, Body::Pressed { on, main, hold, inner: Box::new(inner) })
            }
            Kind::Edit(spec) => {
                let (text, hint) = self.edit(&spec);
                let h = text.height / self.env.scale;
                let baseline = text.baseline / self.env.scale;
                let w = or(room.exact_w, room.w, room.w.min(320.0));
                (w, h, Some(baseline), Body::Edit { spec, text, hint })
            }
            Kind::Scroll(inner) => {
                let inside = Room { w: room.w, h: f32::INFINITY, exact_w: room.exact_w, exact_h: false };
                let inner = self.node(*inner, inside, id.child(0));
                let h = or(room.exact_h, room.h, inner.h.min(room.h));
                let offset = self.ui.scrolls.get(&id).copied().unwrap_or(0.0).clamp(0.0, (inner.h - h).max(0.0));
                (inner.w, h, None, Body::Scroll { inner: Box::new(inner), offset })
            }
            Kind::List(spec) => self.list(spec, room, id),
            Kind::Part(_) | Kind::Press { .. } => unreachable!("parts are built before they are measured"),
        }
    }

    fn down<M: Clone + 'static>(
        &mut self,
        children: Vec<Node<M>>,
        gap: f32,
        align: Align,
        justify: Justify,
        room: Room,
        id: Id,
    ) -> (f32, f32, Option<f32>, Body<M>) {
        let count = children.len();
        let gaps = gap * count.saturating_sub(1) as f32;
        let mut laid: Vec<Option<Laid<M>>> = Vec::with_capacity(count);
        let mut waiting = Vec::new();
        let (mut used, mut shares, mut wide) = (gaps, 0.0, 0.0f32);
        for (i, child) in children.into_iter().enumerate() {
            let child = self.expand(child, id.child(i));
            if let (Length::Fill(share), true) = (child.style.height, room.h.is_finite()) {
                shares += share;
                waiting.push((i, share, child));
                laid.push(None);
                continue;
            }
            let c = self.node(child, Room::loose(room.w, room.h - used), id.child(i));
            used += c.h;
            wide = wide.max(c.w);
            laid.push(Some(c));
        }
        let free = (room.h - used).max(0.0);
        for (i, share, child) in waiting {
            let h = free * share / shares.max(1e-6);
            let c = self.node(child, Room { w: room.w, h, exact_w: false, exact_h: true }, id.child(i));
            wide = wide.max(c.w);
            used += c.h;
            laid[i] = Some(c);
        }
        let w = if room.exact_w { room.w } else { wide };
        let (mut y, between) = spread(justify, if room.exact_h { room.h - used } else { 0.0 }, count);
        let mut first = None;
        let mut out = Vec::with_capacity(count);
        for c in laid.into_iter().flatten() {
            let x = offset(c.style.align.unwrap_or(align), w - c.w);
            first = first.or(c.baseline.map(|b| b + y));
            let next = y + c.h + gap + between;
            out.push((x, y, c));
            y = next;
        }
        (w, used, first, Body::Many(out))
    }

    fn across<M: Clone + 'static>(
        &mut self,
        children: Vec<Node<M>>,
        gap: f32,
        align: Align,
        justify: Justify,
        room: Room,
        id: Id,
    ) -> (f32, f32, Option<f32>, Body<M>) {
        let count = children.len();
        let gaps = gap * count.saturating_sub(1) as f32;
        let mut laid: Vec<Option<Laid<M>>> = Vec::with_capacity(count);
        let mut waiting = Vec::new();
        let (mut used, mut shares) = (gaps, 0.0);
        for (i, child) in children.into_iter().enumerate() {
            let child = self.expand(child, id.child(i));
            if let (Length::Fill(share), true) = (child.style.width, room.w.is_finite()) {
                shares += share;
                waiting.push((i, Some(share), child));
                laid.push(None);
            } else if matches!(child.style.height, Length::Fill(_)) && !room.exact_h {
                waiting.push((i, None, child));
                laid.push(None);
            } else {
                let c = self.node(child, Room::loose(room.w - used, room.h), id.child(i));
                used += c.w;
                laid.push(Some(c));
            }
        }
        // As high as the row means: as high as the others are. So those come last.
        let stretches = |c: &Node<M>| matches!(c.style.height, Length::Fill(_)) && !room.exact_h;
        waiting.sort_by_key(|w| (w.1.is_some(), stretches(&w.2)));
        let mut tallest = laid.iter().flatten().map(|c| c.h).fold(0.0, f32::max);
        let mut free = None;
        for (i, share, child) in waiting {
            let stretch = stretches(&child);
            let h = if stretch && tallest > 0.0 { tallest } else { room.h };
            let exact_h = stretch && tallest > 0.0;
            let inside = match share {
                Some(s) => {
                    let free = *free.get_or_insert((room.w - used).max(0.0));
                    Room { w: free * s / shares.max(1e-6), h, exact_w: true, exact_h }
                }
                None => Room { w: (room.w - used).max(0.0), h, exact_w: false, exact_h },
            };
            let c = self.node(child, inside, id.child(i));
            used += c.w;
            if !stretch {
                tallest = tallest.max(c.h);
            }
            laid[i] = Some(c);
        }
        let of = |c: &Laid<M>| c.style.align.unwrap_or(align);
        let base = |c: &Laid<M>| if of(c) == Align::Baseline { c.baseline } else { None };
        let baseline = laid.iter().flatten().filter_map(base).fold(0.0, f32::max);
        let tall = laid.iter().flatten().map(|c| base(c).map_or(c.h, |b| baseline - b + c.h)).fold(0.0, f32::max);
        let h = if room.exact_h { room.h } else { tall };
        let (mut x, between) = spread(justify, if room.exact_w { room.w - used } else { 0.0 }, count);
        let mut first = None;
        let mut out = Vec::with_capacity(count);
        for c in laid.into_iter().flatten() {
            let y = base(&c).map_or_else(|| offset(of(&c), h - c.h), |b| baseline - b);
            first = first.or(c.baseline.map(|b| b + y));
            let next = x + c.w + gap + between;
            out.push((x, y, c));
            x = next;
        }
        (used, h, first, Body::Many(out))
    }

    fn stack<M: Clone + 'static>(
        &mut self,
        children: Vec<Node<M>>,
        room: Room,
        id: Id,
    ) -> (f32, f32, Option<f32>, Body<M>) {
        let count = children.len();
        let fills = |l: Length| matches!(l, Length::Fill(_));
        let mut order: Vec<(u8, usize, Node<M>)> = Vec::with_capacity(count);
        for (i, child) in children.into_iter().enumerate() {
            let child = self.expand(child, id.child(i));
            // Children that fill a side are measured after those that decide how long that side is.
            let late = u8::from(fills(child.style.width) && !room.exact_w)
                + 2 * u8::from(fills(child.style.height) && !room.exact_h);
            order.push((late, i, child));
        }
        order.sort_by_key(|o| o.0);
        let mut laid: Vec<Option<Laid<M>>> = (0..count).map(|_| None).collect();
        let (mut w, mut h) = (None::<f32>, None::<f32>);
        for (late, i, child) in order {
            let inside = Room {
                w: if late & 1 != 0 { w.unwrap_or(room.w) } else { room.w },
                h: if late & 2 != 0 { h.unwrap_or(room.h) } else { room.h },
                exact_w: false,
                exact_h: false,
            };
            let c = self.node(child, inside, id.child(i));
            if late & 1 == 0 || w.is_none() {
                w = Some(w.unwrap_or(0.0).max(c.w));
            }
            if late & 2 == 0 || h.is_none() {
                h = Some(h.unwrap_or(0.0).max(c.h));
            }
            laid[i] = Some(c);
        }
        let w = if room.exact_w { room.w } else { w.unwrap_or(0.0) };
        let h = if room.exact_h { room.h } else { h.unwrap_or(0.0) };
        let mut first = None;
        let out = laid
            .into_iter()
            .flatten()
            .map(|c| {
                let (x, y) = (offset(c.style.at.0, w - c.w), offset(c.style.at.1, h - c.h));
                first = first.or(c.baseline.map(|b| b + y));
                (x, y, c)
            })
            .collect();
        (w, h, first, Body::Many(out))
    }

    fn text(&mut self, spec: &TextSpec, room: Room) -> Rc<Shaped> {
        let lang = self.env.lang;
        let spans = spec.spans.iter();
        let key = TextKey {
            spans: spans
                .map(|s| (s.0.get(lang).to_owned(), s.1.unwrap_or(spec.face), s.2.unwrap_or(spec.ink)))
                .collect(),
            size: (spec.size * self.env.scale * 64.0).round() as u32,
            line: (spec.size * spec.line * self.env.scale).round() as u32,
            tracking: (spec.tracking * 1000.0).round() as i32,
            width: if room.w.is_finite() { (room.w * self.env.scale).floor() as u32 } else { u32::MAX },
            lines: spec.lines,
            align: if room.exact_w { spec.align } else { crate::text::TextAlign::Start },
            lang,
        };
        self.studio.words.push(key.spans.iter().map(|s| s.0.as_str()).collect());
        self.studio.shaper.shape(&mut self.studio.fonts, key)
    }

    fn edit<M>(&mut self, spec: &EditSpec<M>) -> (Rc<Shaped>, bool) {
        let mut key = TextKey {
            spans: Vec::new(),
            size: (spec.size * self.env.scale * 64.0).round() as u32,
            line: (spec.size * TEXT_LINE * self.env.scale).round() as u32,
            tracking: 0,
            width: u32::MAX,
            lines: 1,
            align: crate::text::TextAlign::Start,
            lang: self.env.lang,
        };
        let (text, face, ink, keep) = match &spec.value {
            Value::Plain(v) if v.is_empty() => (None, Face::Text, Ink::Text3, true),
            Value::Hidden(v, _) if v.is_empty() => (None, Face::Text, Ink::Text3, true),
            Value::Plain(v) => (Some(v.clone()), Face::Medium, Ink::Text, true),
            Value::Hidden(v, true) => (Some(v.reveal().to_owned()), Face::Medium, Ink::Text, false),
            Value::Hidden(v, false) => {
                key.tracking = 120;
                (Some(HIDDEN.repeat(v.len())), Face::Strong, Ink::Text, true)
            }
        };
        let hint = text.is_none();
        let text = text.unwrap_or_else(|| spec.placeholder.get(self.env.lang).to_owned());
        self.studio.words.push(if keep { text.clone() } else { String::new() });
        key.spans.push((text, face, ink));
        let shaped = if keep {
            self.studio.shaper.shape(&mut self.studio.fonts, key)
        } else {
            self.studio.shaper.shape_once(&mut self.studio.fonts, &key)
        };
        (shaped, hint)
    }

    fn list<M: Clone + 'static>(&mut self, spec: ListSpec<M>, room: Room, id: Id) -> (f32, f32, Option<f32>, Body<M>) {
        let all = spec.row * spec.len as f32;
        let h = if room.exact_h { room.h } else { all.min(room.h) };
        let mut state = self.ui.lists.get(&id).cloned().unwrap_or_else(|| ListState::new(spec.selected, spec.row, h));
        state.cursor = state.cursor.min(spec.len.saturating_sub(1));
        state.scroll = state.scroll.clamp(0.0, (all - h).max(0.0));
        let first = (state.scroll / spec.row).floor().max(0.0) as usize;
        let last = (((state.scroll + h) / spec.row).ceil() as usize).min(spec.len);
        let has_focus = self.env.focus == Some(id);
        let mut rows = Vec::with_capacity(last.saturating_sub(first));
        let mut wide = 0.0f32;
        for i in first..last {
            let look = Look {
                env: self.env,
                focused: has_focus && self.ui.keys && state.cursor == i,
                hovered: self.ui.hover_row == Some((id, i)),
                pressed: false,
            };
            let node = (spec.build)(i, &look);
            let inside = Room { w: room.w, h: spec.row, exact_w: room.w.is_finite(), exact_h: true };
            let row = self.node(node, inside, id.child(i + 1));
            wide = wide.max(row.w);
            rows.push((i, row));
        }
        (wide, h, None, Body::List { spec, rows, state })
    }
}

fn offset(align: Align, free: f32) -> f32 {
    match align {
        Align::Start | Align::Baseline => 0.0,
        Align::Center => free / 2.0,
        Align::End => free,
    }
}

/// Where the first child starts and how much is added between two.
fn spread(justify: Justify, free: f32, count: usize) -> (f32, f32) {
    let free = free.max(0.0);
    match justify {
        Justify::Start => (0.0, 0.0),
        Justify::Center => (free / 2.0, 0.0),
        Justify::End => (free, 0.0),
        Justify::Between => (0.0, if count > 1 { free / (count - 1) as f32 } else { 0.0 }),
    }
}

impl Style {
    /// Nothing was asked for that would need a box of its own.
    fn is_plain(&self) -> bool {
        let d = Style::default();
        self.width == d.width
            && self.height == d.height
            && self.max_width == d.max_width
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
    fn take_up<M>(&mut self, mut inner: Node<M>) -> Node<M> {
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
    fn pass_focus(&mut self) -> bool {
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
