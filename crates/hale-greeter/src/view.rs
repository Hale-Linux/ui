//! How the login screen looks. It has the same composition as the lock screen of the desktop.

use crate::{
    people::Person,
    place::{Place, boot_sky, is_roomy},
    screen::{Msg, Scene, Screen, Step},
    system::Power,
    wire::Style,
};
use hale_ui::{
    Align, Env, FILL, Icon, Ink, Justify, Mood, Node, Picture, Place as _, RingState, Words, action, caps_lock, col,
    column, fade, field, heading, icon, link, night_sky, password, picture, pressable, ring, row, scroll, space, stack,
    t, text,
    tokens::{LINE_FOCUS, LINE_HAIRLINE, MOTION_NORMAL, MOTION_QUICK, MOTION_SLOW, Palette, RADIUS},
};
use std::{cell::RefCell, rc::Rc};

/// The two skies for every size of screen that was asked for: the boot screen's and the desktop's.
#[derive(Default)]
pub(crate) struct Pictures(RefCell<Vec<(u32, u32, Skies)>>);

#[derive(Clone)]
struct Skies {
    boot: Rc<Picture>,
    night: Rc<Picture>,
}

impl Pictures {
    fn of(&self, env: &Env) -> Skies {
        let px = |v: f32| (v * env.scale).round() as u32;
        let (w, h) = (px(env.width), px(env.height));
        let mut all = self.0.borrow_mut();
        if let Some((_, _, skies)) = all.iter().find(|p| (p.0, p.1) == (w, h)) {
            return skies.clone();
        }
        let skies = Skies { boot: Rc::new(boot_sky(env)), night: Rc::new(night_sky(w, h)) };
        all.push((w, h, skies.clone()));
        skies
    }
}

/// Something at an exact place. Without a height it is as high as its content.
fn at(x: f32, y: f32, node: impl Into<Node<Msg>>) -> Node<Msg> {
    stack([node.into()]).pad_each(x, y, 0.0, 0.0)
}

pub(crate) fn view(s: &Screen, env: &Env) -> Node<Msg> {
    let there = matches!(s.scene, Scene::Login | Scene::People);
    // 0 is the picture of the boot screen, 1 the login.
    let way = env.ease("way", 0.0, if there { 1.0 } else { 0.0 }, MOTION_SLOW);
    let words = ((way - 0.55) / 0.45).clamp(0.0, 1.0);
    // The desktop starts with the sign of Hale; everything else begins and ends as the boot screen does.
    let sign = if let Scene::Opening(mood) = s.scene { Some(mood.palette()) } else { None };
    let still = match sign {
        Some(_) => Place::sign(env.width, env.height),
        None => Place::boot(env.width, env.height, env.scale),
    };
    let place = still.towards(Place::login(env.width, env.height), way);
    let skies = s.pictures.of(env);

    let mut layers = Vec::new();
    if way > 0.0 {
        layers.push(picture(&skies.night));
    }
    if way < 1.0 {
        let behind = match sign {
            Some(palette) => space().fill().back(Ink::Raw(palette.sky)),
            None => picture(&skies.boot),
        };
        layers.push(behind.opacity(1.0 - way));
    }
    layers.push(match sign {
        Some(palette) => sign_of_hale(env, &place, palette, 1.0 - way),
        None => line(s, env, &place),
    });
    layers.extend(face(s, env, &place, words));
    if words > 0.0 {
        let page = stack([time(s, env), below(s, env, &place), on_the_line(s, env, &place), foot(s, env)]);
        layers.push(page.fill().opacity(words));
    }
    if let Scene::Leaving(what) = &s.scene {
        layers.push(leaving(what, env, 1.0 - way));
    }
    stack(layers).fill()
}

/// The ring on its line.
fn line(s: &Screen, env: &Env, place: &Place) -> Node<Msg> {
    let state = match s.scene {
        Scene::Login if s.failed => RingState::Failed,
        Scene::Login if s.is_busy() => RingState::Working,
        _ => RingState::Idle,
    };
    let [x, y, size, weight] = place.ring;
    let [left, top, long, thick] = place.line;
    stack([
        at(left, top, fade(place.stops(env.palette().text)).width(long).height(thick)),
        at(x, y, ring(state).size(size).stroke(weight)),
    ])
}

/// The ring and its line on their way to the sign: `t` is 1 when they have become it. From there on the
/// start screen of the desktop shows the same.
fn sign_of_hale(env: &Env, place: &Place, to: &Palette, t: f32) -> Node<Msg> {
    let from = env.palette();
    let [x, y, size, weight] = place.ring;
    let [left, top, long, thick] = place.line;
    let bronze = if to.sky == Mood::Day.palette().sky { to.accent } else { to.bronze };
    let stops = place.stops(from.text).into_iter().map(|(at, ink)| (at, ink.mix(to.text, t))).collect();
    let round = ring(RingState::Idle).size(size).stroke(weight).ink(Ink::Raw(from.ring.mix(bronze, t)));
    stack([at(left, top, fade(stops).width(long).height(thick)), at(x, y, round)])
}

/// The picture of the person inside the ring, when there is one.
fn face(s: &Screen, env: &Env, place: &Place, words: f32) -> Option<Node<Msg>> {
    let who = s.who.as_ref().filter(|_| s.scene == Scene::Login && s.step != Step::Name && words > 0.0)?;
    let [x, y, ring, weight] = place.ring;
    // The ring keeps a little air around it, and pulls in when it breaks.
    let gap = weight + 3.0;
    let size = ((ring - 2.0 * gap) * env.scale).round();
    let picture = picture(&s.faces.round(&who.login, size as u32)?);
    let gap = (ring - size / env.scale) / 2.0;
    let seen = env.ease(format!("face {}", who.login).as_str(), 0.0, 1.0, MOTION_NORMAL);
    Some(at(x + gap, y + gap, picture).opacity(seen * words))
}

fn time(s: &Screen, env: &Env) -> Node<Msg> {
    let roomy = is_roomy(env.height);
    let (high, small) = if roomy { (128.0, 26.0) } else { (92.0, 22.0) };
    let y = (env.height * if roomy { 0.235 } else { 0.2 }).round();
    let clock = heading(hale_ui::lang::clock(s.now.hour, s.now.minute)).size(high).center();
    let date = heading(hale_ui::lang::date(s.now.day, s.now.month, s.now.weekday)).size(small).ink(Ink::Text2).center();
    col![clock, date].items(Align::Center).width(FILL).pad_each(0.0, y, 0.0, 0.0)
}

/// Where the content on the line begins and ends.
fn inside(place: &Place) -> (f32, f32) {
    (place.ring[0] + place.ring[2] + 24.0, place.line[0] + place.line[2])
}

fn on_the_line(s: &Screen, env: &Env, place: &Place) -> Node<Msg> {
    let (left, right) = inside(place);
    let ground = place.line[1] + place.line[3];
    let body = match s.scene {
        Scene::People => people(s, env, ground),
        _ if s.step == Step::Accepted => accepted(s),
        _ => answer(s, env),
    };
    // From the top of the screen to the line; the content stands on it.
    let body = body.width(right - left).at(Align::Start, Align::End);
    stack([body]).height(ground).pad_each(left, 0.0, 0.0, 0.0)
}

/// The person's name and the field.
fn answer(s: &Screen, env: &Env) -> Node<Msg> {
    let naming = s.step == Step::Name;
    let hidden = !naming && s.style == Style::Secret;
    let long = |w: &Words| w.get(env.lang).chars().count() > 24;
    let placeholder = if naming {
        t("Kullanıcı adı", "User name")
    } else if s.is_busy() && s.step != Step::Starting {
        t("Bakılıyor", "Checking")
    } else if long(&s.question.words) {
        t("Yanıtın", "Your answer")
    } else {
        s.question.words.clone()
    };
    // A thin space keeps the first letter away from the caret.
    let placeholder = t(format!("\u{a0}{}", placeholder.tr), format!("\u{a0}{}", placeholder.en));
    let rests = s.is_busy() && s.typed.is_empty();
    let input: Node<Msg> = if naming {
        let f = field("answer", "", s.name.clone(), Msg::Named).limit(255).placeholder(placeholder);
        f.on_submit(Msg::Submit).bare().into()
    } else if hidden {
        let f = password("answer", "", &s.typed, Msg::Typed).limit(512).placeholder(placeholder);
        f.reveal(s.shown, Msg::Show).on_submit(Msg::Submit).resting(rests).bare().into()
    } else {
        let typed = |v: String| Msg::Typed(hale_ui::Secret::new(v));
        let f = field("answer", "", s.typed.reveal(), typed).limit(512).placeholder(placeholder);
        f.on_submit(Msg::Submit).resting(rests).bare().into()
    };
    let mut parts = vec![input.autofocus().width(FILL)];
    if hidden && !s.typed.is_empty() {
        let words = if s.shown { t("Gizle", "Hide") } else { t("Göster", "Show") };
        parts.push(link(words, Msg::Show).id("show").size(14.0).into());
    }
    // Weight speaks: it is on the line while one writes there, and on the ring while the answer is checked.
    let on = env.focused("answer") && !rests;
    let weight = env.ease("weight", 2.0, if on { LINE_FOCUS } else { 2.0 }, MOTION_QUICK);
    let bar = space().width(FILL).height(weight).back(if on { Ink::Accent } else { Ink::Border });
    let writing =
        stack([row(parts).gap(12.0).width(FILL).pad_each(0.0, 0.0, 0.0, 10.0), bar.at(Align::Start, Align::End)]);
    let mut left = Vec::new();
    if let Some(who) = s.who.as_ref().filter(|_| !naming) {
        left.push(name_of(who));
    }
    left.push(writing.width(FILL));

    let mut line = vec![column(left).gap(ABOVE).width(FILL)];
    let ready = env.ease("go", 0.0, if s.can_submit() { 1.0 } else { 0.0 }, MOTION_QUICK);
    if ready > 0.0 {
        let words = if naming { t("Devam", "Next") } else { t("Oturum aç", "Log in") };
        let go = action(words, Msg::Submit).enabled(s.can_submit());
        line.push(stack([go.opacity(ready)]).pad_each(0.0, 0.0, 0.0, 2.0));
    }
    let line = row(line).gap(16.0).items(Align::End).width(FILL);
    if naming || !long(&s.question.words) {
        return line;
    }
    let question = text(&s.question.words).size(16.0).lines(4);
    col![question, line].gap(16.0).width(FILL)
}

/// Space between the name and what is written on the line.
const ABOVE: f32 = 8.0;

fn name_of(who: &Person) -> Node<Msg> {
    text(who.name.clone()).medium().lines(1).ink(Ink::Text2).into()
}

/// It is the right person, but Enter has the last word.
fn accepted(s: &Screen) -> Node<Msg> {
    let words =
        if s.said.is_empty() { t("Parola gerekmiyor", "No password needed") } else { t("Hoş geldin", "Welcome") };
    let words = text(words).size(18.0).ink(Ink::Text3).lines(1).width(FILL).pad_each(0.0, 0.0, 0.0, 10.0);
    let mut left: Vec<_> = s.who.iter().map(name_of).collect();
    left.push(words);
    let go = action(t("Oturum aç", "Log in"), Msg::Submit);
    row([column(left).gap(ABOVE).width(FILL), stack([go.into()]).pad_each(0.0, 0.0, 0.0, 2.0)])
        .gap(16.0)
        .items(Align::End)
        .width(FILL)
}

/// Everybody who can log in, on a sheet that rises from the line.
fn people(s: &Screen, env: &Env, ground: f32) -> Node<Msg> {
    const ROW: f32 = 48.0;
    let mut rows = Vec::new();
    for (i, person) in s.people.iter().enumerate() {
        let twice = s.people.iter().filter(|p| p.name == person.name).count() > 1;
        let detail = if twice { person.login.clone() } else { String::new() };
        let current = s.who.as_ref() == Some(person);
        let node = person_row(i, person.name.clone().into(), detail, current, ROW);
        rows.push(if current || (i == 0 && s.who.is_none()) { node.autofocus() } else { node });
    }
    let other = t("Listede olmayan biri", "Someone who is not listed");
    rows.push(person_row(s.people.len(), other, String::new(), false, ROW));

    let high = ROW * rows.len() as f32;
    let room = (ground - env.height * 0.2 - if is_roomy(env.height) { 230.0 } else { 170.0 }).max(3.0 * ROW);
    let list = if high > room {
        stack([scroll("people", column(rows).width(FILL))]).width(FILL).height(room)
    } else {
        column(rows).width(FILL)
    };
    let up = env.ease("sheet", 0.0, 1.0, MOTION_NORMAL);
    let line = LINE_HAIRLINE;
    let sheet =
        stack([list]).width(FILL).back(Ink::Sheet).round_top(RADIUS).edge(Ink::Hairline, [line, line, line, 0.0]);
    // It stands on the line.
    let sheet = stack([sheet.clip()]).width(FILL).pad_each(0.0, 0.0, 0.0, 2.0);
    let title = text(t("Kim oturum açıyor?", "Who is logging in?")).medium().ink(Ink::Text2);
    col![title, sheet].gap(12.0).width(FILL).shift(0.0, (1.0 - up) * 24.0).opacity(up)
}

fn person_row(i: usize, name: Words, detail: String, current: bool, high: f32) -> Node<Msg> {
    let id = format!("person {i}");
    pressable(id.as_str(), Some(Msg::Pick(i)), move |look| {
        let mut parts = vec![text(name).medium().lines(1).width(FILL)];
        if !detail.is_empty() {
            parts.push(text(detail).size(14.0).lines(1).ink(Ink::Text3).into());
        }
        if current {
            parts.push(icon(Icon::Check, 20.0, 1.8, Ink::Accent));
        }
        let back = match (look.focused, look.hovered) {
            (true, _) => Ink::Selection,
            (_, true) => Ink::Hover,
            _ => Ink::Sheet,
        };
        let mut layers = vec![row(parts).gap(16.0).fill().pad_xy(20.0, 0.0)];
        if i > 0 {
            layers.push(space().width(FILL).height(LINE_HAIRLINE).back(Ink::Hairline));
        }
        if look.focused {
            layers.push(space().width(LINE_FOCUS).height(FILL).back(Ink::Accent));
        }
        stack(layers).width(FILL).height(high).back(back)
    })
    .width(FILL)
}

/// What the person should know right now, below the line.
fn below(s: &Screen, env: &Env, place: &Place) -> Node<Msg> {
    let (left, right) = inside(place);
    let mut lines: Vec<Node<Msg>> = Vec::new();
    if s.scene == Scene::Login {
        for said in &s.said {
            let ink = if said.bad { Ink::Red } else { Ink::Text2 };
            let words = text(&said.words).size(15.0).ink(ink);
            lines.push(if said.bad { words.medium() } else { words }.width(FILL));
        }
        if !env.keyboard {
            let words = t("Klavye bağlı değil", "No keyboard is connected");
            lines.push(row([icon(Icon::Keyboard, 20.0, 1.5, Ink::Orange), notice(words)]).gap(8.0));
        } else {
            lines.extend(caps_lock(env));
        }
    }
    let top = place.line[1] + place.line[3] + 16.0;
    at(left, top, column(lines).gap(6.0).width(right - left))
}

fn notice(words: Words) -> Node<Msg> {
    text(words).size(15.0).ink(Ink::Orange).into()
}

/// The lower edge: the keyboard at the left, everything about the computer at the right.
fn foot(s: &Screen, env: &Env) -> Node<Msg> {
    let word = |id: &str, words: Words, on: Msg| -> Node<Msg> { link(words, on).id(id).size(15.0).into() };
    let mut left = Vec::new();
    if let Some(l) = s.layout() {
        left.push(icon(Icon::Keyboard, 20.0, 1.5, Ink::Text3));
        left.push(word("layout", l.name(), Msg::Layout));
    }
    let mut right = Vec::new();
    if s.scene == Scene::People {
        right.push(word("others", t("Vazgeç", "Cancel"), Msg::Back));
    } else if !s.people.is_empty() {
        right.push(word("others", t("Başka kişi", "Someone else"), Msg::People));
    }
    right.push(word("sleep", t("Uyut", "Sleep"), Msg::Power(Power::Sleep)));
    right.push(word("restart", t("Yeniden başlat", "Restart"), Msg::Power(Power::Restart)));
    right.push(word("off", t("Kapat", "Shut down"), Msg::Power(Power::Off)));
    if let Some(b) = s.battery {
        let (tr, en) = (format!("Pil %{}", b.percent), format!("Battery {}%", b.percent));
        let full = b.percent >= 100;
        let words = if b.plugged && !full { t(tr + ", doluyor", en + ", charging") } else { t(tr, en) };
        let ink = if b.percent <= 10 && !b.plugged { Ink::Red } else { Ink::Text2 };
        right.push(text(words).size(15.0).figures().ink(ink).into());
    }
    let margin = if env.width >= 1600.0 { 40.0 } else { 28.0 };
    row([row(left).gap(8.0), row(right).gap(24.0)])
        .justify(Justify::Between)
        .width(FILL)
        .pad_xy(margin, margin - 6.0)
        .at(Align::Start, Align::End)
}

/// The words of the boot screen, at its place and in its size.
fn leaving(words: &Words, env: &Env, opacity: f32) -> Node<Msg> {
    let place = Place::boot(env.width, env.height, env.scale);
    let y = place.line[1] + place.ring[2] * 28.0 / 121.0;
    text(words).medium().ink(Ink::Text2).center().width(FILL).pad_each(0.0, y, 0.0, 0.0).opacity(opacity)
}
