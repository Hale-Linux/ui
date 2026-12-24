//! How the window looks: the desktop goes dark, and a sheet stands on the line in the middle.

use crate::{
    actions::Fact,
    window::{Msg, Step, Window},
};
use hale_ui::{
    Align, Env, FILL, Icon, Ink, Length, Node, Place as _, RingState, Words, action, caps_lock, col, column, fade,
    field, heading, icon, key_cap, link, password, ring, row, same, scroll, space, spring, stack, t, text,
    tokens::{LINE_FOCUS, LINE_HAIRLINE, MOTION_NORMAL, MOTION_QUICK, RADIUS},
};

/// Width of the sheet, and where everything written on it begins and ends.
const WIDE: f32 = 760.0;
const LEFT: f32 = 100.0;
const RIGHT: f32 = 40.0;
/// The ring on the line.
const RING: f32 = 44.0;
/// Column of the names beside the facts.
const NAMES: f32 = 104.0;
/// How dark the desktop gets.
const DARK: f32 = 0.62;

pub(crate) fn view(w: &Window, env: &Env) -> Node<Msg> {
    let there = w.step != Step::Over;
    let ms = if there { MOTION_NORMAL } else { MOTION_QUICK };
    let up = env.ease("up", 0.0, if there { 1.0 } else { 0.0 }, ms);
    let dark = space().fill().back(Ink::Raw(env.palette().sky.fade(DARK * up)));
    let wide = WIDE.min(env.width - 48.0);
    // The line is a little below the middle, so that the sheet above it is in the middle.
    let ground = (env.height * if env.height >= 860.0 { 0.64 } else { 0.68 }).round();
    let sheet = stack([sheet(w, env, wide, ground)]).width(wide).at(Align::Center, Align::End);
    // What fades is as large as the screen: the shadow of the sheet reaches below the line.
    let above = stack([stack([sheet]).width(FILL).height(ground)]).fill().shift(0.0, (1.0 - up) * 24.0).opacity(up);
    stack([dark, above]).fill()
}

fn sheet(w: &Window, env: &Env, wide: f32, ground: f32) -> Node<Msg> {
    let line = LINE_HAIRLINE;
    let page = &w.page;
    let mut head = vec![text(&page.who).medium().ink(Ink::Text2).lines(1).width(FILL)];
    if w.waiting > 0 {
        let n = w.waiting;
        let words = if n == 1 {
            t("Bir istek daha var", "One more request")
        } else {
            t(format!("{n} istek daha var"), format!("{n} more requests"))
        };
        head.push(text(words).size(14.0).ink(Ink::Text3).lines(1).into());
    }
    let mut body = vec![row(head).gap(24.0).width(FILL), space().height(6.0)];
    body.push(heading(&page.what).size(32.0).lines(3).width(FILL));
    if let Some(note) = &page.note {
        body.push(space().height(12.0));
        body.push(text(note).lines(4).ink(Ink::Text2).width(FILL));
    }
    if !page.facts.is_empty() {
        body.push(space().height(20.0));
        body.push(facts(&page.facts, 14.0));
    }
    let open = env.ease("details", 0.0, if w.details { 1.0 } else { 0.0 }, MOTION_QUICK);
    if w.details {
        body.push(space().height(20.0));
        body.push(space().width(FILL).height(line).back(Ink::Hairline));
        body.push(space().height(16.0));
        body.push(facts(&page.details, 14.0).opacity(open));
    }
    let top = 32.0;
    let foot = foot(w, env, wide);
    // Long texts scroll; the answer never leaves the screen.
    let room = ground - top - FOOT - 24.0;
    let body = column(body).width(FILL);
    let body = stack([scroll("body", body).height(Length::Auto)]).width(FILL).max_height(room);
    let all = col![body.pad_each(LEFT, top, RIGHT, 0.0), foot].width(FILL);
    all.back(Ink::Sheet).round_top(RADIUS).edge(Ink::Hairline, [line, line, line, 0.0]).shadow(40.0)
}

/// Height of everything below the texts.
const FOOT: f32 = 148.0;

fn facts(all: &[Fact], size: f32) -> Node<Msg> {
    let rows = all.iter().map(|f| {
        let value = text(same(f.value.clone())).size(size).lines(3).ink(Ink::Text);
        let value = if f.code { value.mono() } else { value };
        row([text(&f.name).size(size).ink(Ink::Text3).lines(1).width(NAMES), value.width(FILL)])
            .gap(16.0)
            .items(Align::Start)
            .width(FILL)
    });
    column(rows.collect::<Vec<_>>()).gap(8.0).width(FILL)
}

/// Why, what else one can do, and the answer on the line.
fn foot(w: &Window, env: &Env, wide: f32) -> Node<Msg> {
    let mut links = Vec::new();
    if !w.page.details.is_empty() {
        let words = if w.details { t("Daha az", "Less") } else { t("Ayrıntılar", "Details") };
        links.push(link(words, Msg::Details).id("details").into());
    }
    links.push(row([link(t("Vazgeç", "Cancel"), Msg::Refuse).id("refuse").into(), key_cap("Esc").into()]).gap(10.0));
    let words = row([row(why(w, env)).gap(8.0).width(FILL), row(links).gap(24.0)]).gap(24.0).width(FILL).height(32.0);

    let state = match w.step {
        Step::Over => RingState::Idle,
        _ if w.is_busy() => RingState::Working,
        _ if w.failed => RingState::Failed,
        _ => RingState::Waiting,
    };
    let on = env.focused("answer") && !w.is_busy();
    let weight = env.ease("weight", 2.0, if on { LINE_FOCUS } else { 2.0 }, MOTION_QUICK);
    let color = env.palette().text;
    // The ring's line: it begins under the ring and gets quiet to the right.
    let ground = fade(vec![(0.0, color.fade(0.9)), (0.3, color.fade(0.5)), (1.0, color.fade(0.16))]);
    let ground = ground.width(FILL).height(2.0).at(Align::Start, Align::End);
    let ring =
        stack([ring(state).size(RING).stroke(3.0).into()]).pad_each((LEFT - 24.0 - RING).max(0.0), 0.0, 0.0, 0.0);
    let ring = ring.at(Align::Start, Align::End);
    let field = answer(w, env, on, weight).width(wide - LEFT - RIGHT).at(Align::Start, Align::End);
    let line = stack([
        stack([ground]).fill().pad_each(LEFT - 24.0 - RING / 2.0, 0.0, 0.0, 0.0),
        ring,
        stack([field]).fill().pad_each(LEFT, 0.0, 0.0, 0.0),
    ]);
    let words = words.pad_each(LEFT, 0.0, RIGHT, 0.0);
    col![space().height(28.0), words, space().height(16.0), line.width(FILL).height(FOOT - 28.0 - 32.0 - 16.0)]
        .width(FILL)
}

/// At the left above the line: why a password, or what the person should know right now.
fn why(w: &Window, env: &Env) -> Vec<Node<Msg>> {
    let notice = |i: Icon, words: Words| {
        vec![icon(i, 18.0, 1.5, Ink::Orange), text(words).size(15.0).lines(1).ink(Ink::Orange).into()]
    };
    if let Some((words, bad)) = &w.said {
        let words = text(words).size(15.0).lines(2);
        return vec![if *bad { words.medium().ink(Ink::Red) } else { words.ink(Ink::Text2) }.into()];
    }
    if !env.keyboard {
        return notice(Icon::Keyboard, t("Klavye bağlı değil", "No keyboard is connected"));
    }
    if !w.question.password && is_long(&w.question.words, env) {
        return vec![text(&w.question.words).size(15.0).lines(2).into()];
    }
    match w.who().filter(|p| !p.me) {
        Some(p) => {
            let (tr, en) = (format!("Yönetici: {}", p.name), format!("Administrator: {}", p.name));
            let mut all = vec![text(t(tr, en)).size(15.0).lines(1).into()];
            if w.people.len() > 1 {
                all.push(link(t("Başka biri", "Someone else"), Msg::Person).id("person").size(15.0).into());
            }
            all
        }
        None => vec![text(&w.page.why).size(15.0).ink(Ink::Text2).lines(1).into()],
    }
}

fn is_long(words: &Words, env: &Env) -> bool {
    words.get(env.lang).chars().count() > 26
}

/// The field, its line and the main action.
fn answer(w: &Window, env: &Env, on: bool, weight: f32) -> Node<Msg> {
    let placeholder = if w.step == Step::Over {
        Words::default()
    } else if w.is_busy() {
        t("Bakılıyor", "Checking")
    } else if w.question.password && w.who().is_some_and(|p| !p.me) {
        t("Yöneticinin parolası", "The administrator's password")
    } else if w.question.password {
        t("Parolan", "Your password")
    } else if is_long(&w.question.words, env) {
        t("Yanıtın", "Your answer")
    } else {
        w.question.words.clone()
    };
    // A thin space keeps the first letter away from the caret.
    let placeholder = t(format!("\u{a0}{}", placeholder.tr), format!("\u{a0}{}", placeholder.en));
    let rests = w.is_busy() || w.step == Step::Over;
    let mut parts = Vec::new();
    if w.page.no_answer {
        parts.push(spring());
    } else if w.visible {
        let typed = |v: String| Msg::Typed(hale_ui::Secret::new(v));
        let f = field("answer", "", w.typed.reveal(), typed).limit(500).placeholder(placeholder);
        parts.push(Node::from(f.on_submit(Msg::Submit).resting(rests).bare()).autofocus().width(FILL));
    } else {
        let f = password("answer", "", &w.typed, Msg::Typed).limit(500).placeholder(placeholder);
        let f = f.reveal(w.shown, Msg::Show).on_submit(Msg::Submit).resting(rests).bare();
        parts.push(Node::from(f).autofocus().width(FILL));
        if !rests {
            parts.extend(caps_lock(env));
        }
        if !w.typed.is_empty() {
            let words = if w.shown { t("Gizle", "Hide") } else { t("Göster", "Show") };
            parts.push(link(words, Msg::Show).id("show").size(14.0).into());
        }
    }
    let bar = space().width(FILL).height(weight).back(if on { Ink::Accent } else { Ink::Border });
    let writing =
        stack([row(parts).gap(12.0).width(FILL).pad_each(0.0, 0.0, 0.0, 12.0), bar.at(Align::Start, Align::End)]);
    let go = action(&w.page.action, Msg::Submit).enabled(w.can_submit());
    row([writing.width(FILL), stack([go.into()]).pad_each(0.0, 0.0, 0.0, 2.0)]).gap(20.0).items(Align::End).width(FILL)
}
