//! Turns a laid out page into shapes and into the places that react to the person.

use crate::{
    env::{Env, Id},
    geom::{Px, Rect},
    lang::Words,
    layout::{Body, Laid},
    node::{EditSpec, InputFn, Value},
    raster::{Corners, RingShape, RingState},
    scene::{Item, Shape, Studio},
    text::{Mask, Shaped},
    tokens::{Ink, LINE_REST},
    ui::{ListState, Ui},
};
use std::rc::Rc;

/// Something on screen that reacts.
pub(crate) struct Region<M> {
    pub id: Id,
    pub rect: Rect,
    /// The part of it that can be seen.
    pub clip: Rect,
    pub autofocus: bool,
    /// The scroll area it is in.
    pub inside: Option<Id>,
    pub what: What<M>,
}

pub(crate) enum What<M> {
    Press {
        on: Option<M>,
        main: bool,
        hold: f32,
    },
    Edit {
        value: Value,
        on_input: InputFn<M>,
        on_submit: Option<M>,
        limit: usize,
        text: Rc<Shaped>,
        slide: f32,
    },
    Scroll {
        /// How far it has to move to show its end on this screen.
        most: f32,
        /// The same on the screen that has the least room for it.
        far: f32,
        /// How much of it that screen shows at once.
        page: f32,
    },
    List {
        len: usize,
        row: f32,
        state: ListState,
        on_pick: Rc<dyn Fn(usize) -> M>,
        follow: bool,
        names: Rc<dyn Fn(usize) -> Words>,
    },
}

impl<M> What<M> {
    /// What it is called when something is wrong with it.
    pub fn name(&self) -> &'static str {
        match self {
            What::Press { .. } => "a button",
            What::Edit { .. } => "a field",
            What::List { .. } => "a list",
            What::Scroll { .. } => "a scroll area",
        }
    }
}

impl<M> Region<M> {
    /// Whether Tab stops here.
    pub fn stops(&self) -> bool {
        match &self.what {
            What::Press { on, .. } => on.is_some(),
            What::Edit { .. } => true,
            What::List { len, .. } => *len > 0,
            What::Scroll { far, .. } => *far > 0.5,
        }
    }
}

pub(crate) struct Emitter<'a, M> {
    pub env: &'a Env,
    pub ui: &'a mut Ui,
    pub studio: &'a mut Studio,
    pub items: Vec<Item>,
    pub regions: Vec<Region<M>>,
    inside: Option<Id>,
}

/// Width of the bar that shows where in a long page one is.
const BAR: f32 = LINE_REST;

impl<'a, M: Clone + 'static> Emitter<'a, M> {
    pub fn new(env: &'a Env, ui: &'a mut Ui, studio: &'a mut Studio) -> Self {
        Self { env, ui, studio, items: Vec::with_capacity(64), regions: Vec::with_capacity(16), inside: None }
    }

    fn push(&mut self, area: Px, clip: Rect, shape: Shape) {
        self.items.push(Item { area, clip: clip.px(self.env.scale), shape });
    }

    fn fill(&mut self, rect: Rect, clip: Rect, ink: Ink, radius: f32) {
        let color = ink.of(self.env.palette());
        let radius = radius * self.env.scale;
        self.push(rect.px(self.env.scale), clip, Shape::Fill { color, radius, corners: Corners::ALL });
    }

    pub fn emit(&mut self, laid: Laid<M>, x: f32, y: f32, clip: Rect) {
        let scale = self.env.scale;
        let style = &laid.style;
        if style.opacity <= 0.0 {
            return;
        }
        let rect = Rect::new(x + style.shift.0, y + style.shift.1, laid.w, laid.h);
        let area = rect.px(scale);
        let radius = self.env.round(style.radius, laid.w.min(laid.h)) * scale;
        let corners = style.corners;
        let palette = self.env.palette();
        let layer = style.opacity < 1.0 || style.clip && style.radius > 0.0;
        if layer {
            let around = if style.clip { area } else { area.grow((style.shadow * scale) as i32 + 8) };
            let opacity = (style.opacity * 255.0).round() as u8;
            let radius = if style.clip { radius } else { 0.0 };
            self.push(around, clip, Shape::Open { opacity, radius, corners });
        }
        if style.shadow > 0.0 {
            let blur = style.shadow * scale;
            let color = palette.shadow;
            self.push(area.grow(blur.ceil() as i32), clip, Shape::Shadow { blur, color });
        }
        if let Some(ink) = style.back {
            self.push(area, clip, Shape::Fill { color: ink.of(palette), radius, corners });
        }
        if let Some(edge) = style.edge {
            let px = |v: f32| if v <= 0.0 { 0 } else { ((v * scale).round() as i32).max(1) };
            let shape = Shape::Frame { color: edge.ink.of(palette), radius, corners, edge: edge.width.map(px) };
            self.push(area, clip, shape);
        }
        let inner_clip = if style.clip { both(clip, rect) } else { clip };
        let (left, top) = (rect.x + style.pad[0], rect.y + style.pad[1]);
        let content = Rect::new(left, top, rect.w - style.pad[0] - style.pad[2], rect.h - style.pad[1] - style.pad[3]);
        self.body(laid.body, laid.id, laid.autofocus, rect, content, inner_clip);
        if layer {
            self.push(area, clip, Shape::Close);
        }
    }

    fn body(&mut self, body: Body<M>, id: Id, autofocus: bool, rect: Rect, content: Rect, clip: Rect) {
        let scale = self.env.scale;
        let palette = self.env.palette();
        let (x, y) = (content.x, content.y);
        match body {
            Body::Empty => {}
            Body::Many(children) => children.into_iter().for_each(|(dx, dy, c)| self.emit(c, x + dx, y + dy, clip)),
            Body::Text(text) => self.text(text, x * scale, (y * scale).round() as i32, clip),
            Body::Ring { state, stroke, ink } => {
                let turn = if state == RingState::Working { self.env.turn(rect.w) } else { 0.0 };
                let ring = RingShape {
                    cx: (x + content.w / 2.0) * scale,
                    cy: (y + content.h / 2.0) * scale,
                    size: content.w * scale,
                    stroke: stroke * scale,
                    state,
                    turn,
                };
                self.push(ring.bounds(), clip, Shape::Ring { ring, color: ink.of(palette) });
            }
            Body::Icon { icon, stroke, ink } => {
                let mask: Rc<Mask> = self.studio.icons.get(icon, content.w * scale, stroke * scale);
                let (px, py) = ((x * scale).round() as i32, (y * scale).round() as i32);
                let area = Px::new(px, py, px + mask.w, py + mask.h);
                self.push(area, clip, Shape::Icon { mask, color: ink.of(palette) });
            }
            Body::Gradient(stops) => self.push(content.px(scale), clip, Shape::Gradient { stops }),
            Body::Picture(picture) => self.push(content.px(scale), clip, Shape::Picture { picture }),
            Body::Pressed { on, main, hold, inner } => {
                self.region(id, rect, clip, autofocus, What::Press { on, main, hold });
                self.emit(*inner, x, y, clip);
            }
            Body::Edit { spec, text, hint } => {
                let slide = self.edit(id, &spec, &text, hint, content, clip);
                let what = What::Edit {
                    value: spec.value,
                    on_input: spec.on_input,
                    on_submit: spec.on_submit,
                    limit: spec.limit,
                    text,
                    slide,
                };
                self.region(id, rect, clip, autofocus, what);
            }
            Body::Scroll { inner, offset } => {
                let view = both(clip, rect);
                let (all, before) = (inner.h, self.inside.replace(id));
                let most = (all - content.h).max(0.0);
                self.region(id, rect, clip, autofocus, What::Scroll { most, far: most, page: content.h });
                self.regions.last_mut().expect("just added").inside = before;
                self.emit(*inner, x, y - offset, view);
                self.inside = before;
                self.bar(content, clip, offset, all);
            }
            Body::List { spec, rows, state } => {
                let view = both(clip, rect);
                let all = spec.row * spec.len as f32;
                for (i, row) in rows {
                    self.emit(row, x, y + i as f32 * spec.row - state.scroll, view);
                }
                self.bar(content, clip, state.scroll, all);
                let what = What::List {
                    len: spec.len,
                    row: spec.row,
                    state,
                    on_pick: spec.on_pick,
                    follow: spec.follow,
                    names: spec.names,
                };
                self.region(id, rect, clip, autofocus, what);
            }
        }
    }

    fn region(&mut self, id: Id, rect: Rect, clip: Rect, autofocus: bool, what: What<M>) {
        self.regions.push(Region { id, rect, clip: both(clip, rect), autofocus, inside: self.inside, what });
    }

    fn text(&mut self, text: Rc<Shaped>, x: f32, y: i32, clip: Rect) {
        let spill = (text.size * 0.4).ceil() as i32;
        let area = Px::new(
            x.floor() as i32 - spill,
            y - spill,
            (x + text.width).ceil() as i32 + spill,
            y + text.height.ceil() as i32 + spill,
        );
        self.push(area, clip, Shape::Text { text, x, y, fade: 1.0 });
    }

    /// Draws a line of text that is being written, and returns how far it is moved to the left.
    fn edit(&mut self, id: Id, spec: &EditSpec<M>, text: &Rc<Shaped>, hint: bool, area: Rect, clip: Rect) -> f32 {
        let value = &spec.value;
        let scale = self.env.scale;
        let focused = self.env.focus == Some(id);
        let caret = self.ui.carets.get(&id).copied().unwrap_or_default();
        let x_of = |byte: usize| if hint { 0.0 } else { text.x_of(shown(value, byte)) };
        let (at, room) = (x_of(caret.at), area.w * scale - 3.0 * scale);
        let mut slide = self.ui.slides.get(&id).copied().unwrap_or(0.0);
        slide = if focused { slide.min(at).max(at - room) } else { 0.0 };
        slide = slide.clamp(0.0, (text.width - room).max(0.0));
        self.ui.slides.insert(id, slide);
        let view = both(clip, Rect::new(area.x - 2.0, area.y - 4.0, area.w + 4.0, area.h + 8.0));
        let left = area.x * scale - slide;
        let range = caret.range();
        if focused && !range.is_empty() && !hint {
            let (from, to) = (x_of(range.start), x_of(range.end));
            let mark = Rect::new((left + from) / scale, area.y, (to - from) / scale, area.h);
            self.fill(mark, view, Ink::Selection, 0.0);
        }
        self.text(text.clone(), left, (area.y * scale).round() as i32, view);
        if focused && !spec.rests {
            let high = area.h - 2.0;
            let x = ((left + at) / scale).min(area.x + area.w - 2.0);
            self.fill(Rect::new(x, area.y + 1.0, 2.0, high), view, Ink::Accent, 0.0);
        }
        slide
    }

    /// The thin bar at the right of something longer than its place.
    fn bar(&mut self, view: Rect, clip: Rect, offset: f32, all: f32) {
        if all <= view.h + 0.5 {
            return;
        }
        let high = (view.h * view.h / all).max(24.0);
        let top = view.y + (view.h - high) * (offset / (all - view.h)).clamp(0.0, 1.0);
        self.fill(Rect::new(view.x + view.w - BAR, top, BAR, high), clip, Ink::Border, 0.0);
    }
}

/// Where the letter at `byte` of a value starts in what is shown.
pub(crate) fn shown(value: &Value, byte: usize) -> usize {
    match value {
        Value::Hidden(v, false) => {
            let text = v.reveal();
            let end = (0..=byte.min(text.len())).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
            text[..end].chars().count() * '•'.len_utf8()
        }
        _ => byte,
    }
}

/// The other way round: the letter of the value at a place in what is shown.
pub(crate) fn meant(value: &Value, byte: usize) -> usize {
    match value {
        Value::Hidden(v, false) => {
            let n = byte / '•'.len_utf8();
            v.reveal().char_indices().nth(n).map_or(v.reveal().len(), |c| c.0)
        }
        _ => byte,
    }
}

fn both(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.max(b.x), a.y.max(b.y));
    Rect::new(x, y, ((a.x + a.w).min(b.x + b.w) - x).max(0.0), ((a.y + a.h).min(b.y + b.h) - y).max(0.0))
}
