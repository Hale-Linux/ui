//! How the approval screen looks: the request on the left, the ring with the keys on the right.

mod keys;
mod request;

use crate::{
    flow::{End, Flow, Msg, Outside, Page, Step},
    wire::Pending,
};
use hale_ui::{Id, prelude::*};

/// Measures of the drafts are given for a ring this large.
const DRAFT: f32 = 854.0;

/// Where everything is on a screen with room for the ring beside the text.
#[derive(Clone, Copy)]
struct Sizes {
    width: f32,
    height: f32,
    side: f32,
    /// Outer diameter of the ring.
    ring: f32,
    /// How far the echoes of the ring reach beyond it.
    echo: f32,
    /// The column in the middle of the ring is this wide.
    inner: f32,
    small: bool,
}

impl Sizes {
    fn of(env: &Env) -> Self {
        // On a very large screen everything stays together in the middle.
        let (width, height) = (env.width.min(1920.0), env.height.min(1080.0));
        let ring = (height * 0.79).min(width * 0.444);
        let small = env.compact();
        Self { width, height, side: env.margin(), ring, echo: 71.0 * ring / DRAFT, inner: ring * 0.62, small }
    }

    fn pick<T>(&self, small: T, large: T) -> T {
        if self.small { small } else { large }
    }

    /// Whether the ring fits beside the text.
    fn wide(&self) -> bool {
        self.width >= 1180.0 && self.height >= 680.0
    }

    /// Room for the text beside the ring.
    fn column(&self) -> f32 {
        self.width - 2.0 * self.side - self.ring - self.echo - self.pick(24.0, 48.0)
    }
}

/// The page for the current state.
pub(crate) fn view<O: Outside + 'static>(flow: &Flow<O>, env: &Env) -> Node<Msg> {
    let s = Sizes::of(env);
    let page = if s.wide() { beside(flow, env, s) } else { below(flow, env, s) };
    stack([page.width(s.width).height(s.height).at(Align::Center, Align::Center)]).fill().back(Ink::Sky)
}

fn beside<O: Outside + 'static>(flow: &Flow<O>, env: &Env, s: Sizes) -> Node<Msg> {
    let state = state(flow, env);
    let text = col![
        space().height(s.pick(84.0, 176.0)),
        request::left(flow, env, s.pick(44.0, 62.0)).width(FILL).height(FILL),
        foot(s.pick(14.0, 16.0)).pad_each(0.0, s.pick(18.0, 28.0), 0.0, s.pick(30.0, 48.0)),
    ];
    let mut all = Vec::new();
    // A broken ring stands alone.
    if state != RingState::Failed {
        all.push(echoes(state, s, env).at(Align::End, Align::Center).shift(s.echo - s.side, 0.0));
    }
    all.extend([
        disc(state, s).at(Align::End, Align::Center).shift(-s.side, 0.0),
        text.width(s.column()).height(FILL).at(Align::Start, Align::Start).shift(s.side, 0.0),
        stack([keys::inside(flow, env, s)])
            .width(s.ring)
            .height(s.ring)
            .at(Align::End, Align::Center)
            .shift(-s.side, 0.0),
        top(flow, env).pad_each(s.side, s.pick(24.0, 44.0), s.side, 0.0).width(FILL),
    ]);
    stack(all)
}

/// Upright, small or low screens: everything in one column, the keys in a row at the bottom.
fn below<O: Outside + 'static>(flow: &Flow<O>, env: &Env, s: Sizes) -> Node<Msg> {
    let tight = s.width < 900.0 || s.height < 600.0;
    let side = if tight { 28.0 } else { s.side };
    let (size, line) = if tight { (72.0, 3.0) } else { (120.0, 4.0) };
    let bottom = row![ring(state(flow, env)).size(size).stroke(line), keys::along(flow, env, s, tight)]
        .gap(if tight { 20.0 } else { 36.0 })
        .width(FILL);
    let mut all = vec![
        top(flow, env),
        request::left(flow, env, if tight { 26.0 } else { 44.0 }).width(FILL).height(FILL),
        rule(),
        bottom,
    ];
    if s.height > 560.0 {
        all.push(foot(14.0));
    }
    column(all).gap(if tight { 16.0 } else { 28.0 }).pad_xy(side, if tight { 20.0 } else { 36.0 })
}

/// What the ring shows.
fn state<O: Outside>(flow: &Flow<O>, env: &Env) -> RingState {
    if !env.keyboard {
        return RingState::Waiting;
    }
    match flow.page() {
        Page::Opening(true) => RingState::Working,
        Page::Closed(c) if matches!(c.step, Step::Checking(_)) => RingState::Working,
        Page::Closed(_) => RingState::Waiting,
        Page::Asking(a) => match a.step {
            Step::Checking(_) => RingState::Working,
            Step::Password { .. } => RingState::Waiting,
            Step::Hold => match env.held(hold_id(&a.item)) {
                held if held > 0.0 => RingState::Closing(held),
                _ => RingState::Waiting,
            },
        },
        Page::Sent { yes: true, .. } => {
            // The answer mostly comes at once; the ring only starts to travel when it does not.
            let waited = env.now - flow.since;
            if waited < 400.0 {
                env.again_in(400.0 - waited);
                RingState::Idle
            } else {
                RingState::Working
            }
        }
        Page::Said { end: End::Bad, .. } => RingState::Failed,
        Page::Opening(false) | Page::Nothing | Page::Sent { .. } | Page::Said { .. } => RingState::Idle,
    }
}

/// Names the key for exactly this request: when the request changes, a key that is held counts no more.
fn hold_id(item: &Pending) -> Id {
    Id::new(&format!("hold {} {}", item.id, item.hash))
}

/// Names the text of exactly this request: when it changes, it has to be read again.
fn read_id(item: &Pending) -> Id {
    Id::new(&format!("read {} {}", item.id, item.hash))
}

/// The quiet circles around the ring, each fainter than the one before.
fn echoes(state: RingState, s: Sizes, env: &Env) -> Node<Msg> {
    let by = s.ring / DRAFT;
    let shape = if state == RingState::Working { RingState::Idle } else { state };
    let mut around = s.ring / 2.0 + by;
    let circle = |i: u8| {
        around += f32::from(6 + i) * by;
        let ink = Ink::Raw(env.palette().ring.fade(0.34 - 0.042 * f32::from(i)));
        ring(shape).size(2.0 * around).stroke(1.0).ink(ink).at(Align::Center, Align::Center)
    };
    let size = s.ring + 2.0 * s.echo;
    stack((0..7).map(circle)).width(size).height(size)
}

fn disc(state: RingState, s: Sizes) -> Node<Msg> {
    let line = 14.0 * s.ring / DRAFT;
    let ring = ring(state).size(s.ring).stroke(line).node();
    if state == RingState::Failed {
        return ring;
    }
    let ground = space().width(s.ring - line).height(s.ring - line).radius(s.ring / 2.0).back(Ink::Sheet);
    stack([ground.at(Align::Center, Align::Center), ring])
}

fn top<O: Outside>(flow: &Flow<O>, env: &Env) -> Node<Msg> {
    let size = env.pick(18.0, 22.0);
    let (hour, minute) = flow.outside.clock(flow.outside.now());
    row![
        ring(RingState::Waiting).size(size * 1.3).stroke(size * 0.13),
        heading(t("Hale onay ekranı", "Hale approval screen")).size(size),
        spring().height(1.0),
        heading(hale_ui::lang::clock(hour, minute)).size(size),
    ]
    .gap(size * 0.6)
    .width(FILL)
}

fn foot(size: f32) -> Node<Msg> {
    let first = t(
        "Masaüstünün dışındasın. Burada yalnızca bilgisayara bağlı klavye çalışır.",
        "You are outside the desktop. Only a keyboard connected to it works here.",
    );
    let second = t(
        "Programlar bu ekranı göremez, senin yerine tuşa da basamaz.",
        "Programs cannot see this screen, and they cannot press keys for you.",
    );
    col![text(first).size(size).ink(Ink::Text2), text(second).size(size).ink(Ink::Text2)].gap(2.0)
}
