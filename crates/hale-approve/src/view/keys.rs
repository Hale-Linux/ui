//! The right side: what the person can do, with pictures of the keys.

use super::{Sizes, hold_id, read_id, request::both};
use crate::{
    flow::{Asking, Closed, End, Flow, HOLD, Msg, Outside, Page, Step},
    plain,
};
use hale_ui::{prelude::*, pressable};
use std::borrow::Cow;

const FIELD: &str = "password";

/// What is in the ring.
pub(super) fn inside<O: Outside + 'static>(flow: &Flow<O>, env: &Env, s: Sizes) -> Node<Msg> {
    let middle = |parts: Vec<Node<Msg>>, gap: f32| {
        column(parts).gap(gap).items(Align::Center).width(s.inner).at(Align::Center, Align::Center)
    };
    let word = |words: Words| Node::from(text(words).size(22.0).strong());
    if !env.keyboard {
        let icon = hale_ui::icon(Icon::Keyboard, s.pick(72.0, 96.0), s.pick(4.0, 5.0), Ink::Text);
        return middle(vec![icon, word(t("Klavye bekleniyor", "Waiting for a keyboard"))], 16.0);
    }
    match flow.page() {
        Page::Opening(false) => space(),
        Page::Opening(true) => middle(vec![word(t("Bağlanıyor", "Connecting"))], 0.0),
        Page::Nothing => middle(vec![word(state_word(RingState::Idle)), go_on(s, true)], 28.0),
        Page::Sent { yes, .. } => middle(vec![done(answered(*yes), Words::default(), None, s)], 0.0),
        Page::Said { .. } if flow.last.is_none() => {
            middle(vec![word(state_word(RingState::Failed)), go_on(s, true)], 28.0)
        }
        Page::Said { end, title, text, last } => {
            let sign = (*end == End::Yes).then_some(Icon::Check);
            let mut parts = vec![done(both(title), both(text), sign, s)];
            if *end == End::Bad {
                parts.push(go_on(s, *last));
            }
            middle(parts, 32.0)
        }
        Page::Closed(c) => {
            let lead = t("Önce parolanı yaz.", "Type your password first.");
            let go = t("İstekleri göster", "Show the requests");
            let main = ask_password(flow, c.locked.uid, &c.step, (lead, go), s);
            middle(vec![closed(c, s.pick(18.0, 22.0)), main, divider(s), back(s.pick(16.0, 18.0))], s.pick(20.0, 30.0))
        }
        Page::Asking(a) => {
            let main = if a.step == Step::Hold {
                hold(env, a, s)
            } else {
                let lead = t("Bunun için parolan da gerekiyor.", "This also needs your password.");
                let go = t("Parolayı denetle", "Check the password");
                ask_password(flow, a.item.uid, &a.step, (lead, go), s)
            };
            let size = s.pick(18.0, 22.0);
            middle(vec![waiting(flow, a, size), main, divider(s), no(s.pick(16.0, 18.0))], s.pick(20.0, 30.0))
        }
    }
}

fn divider(s: Sizes) -> Node<Msg> {
    space().width(s.pick(220.0, 260.0)).height(1.0).back(Ink::Hairline)
}

/// The same in one row, for screens without room for the large ring.
pub(super) fn along<O: Outside + 'static>(flow: &Flow<O>, env: &Env, s: Sizes, tight: bool) -> Node<Msg> {
    let size = if tight { 14.0 } else { 16.0 };
    let pair = |title: Words, detail: Words| {
        let mut words = vec![Node::from(text(title).size(size).strong())];
        if !detail.is_empty() {
            words.push(text(detail).size(size).ink(Ink::Text2).into());
        }
        column(words).width(FILL)
    };
    let one = |title: Words| pair(title, Words::default());
    let s = Sizes { small: true, ..s };
    if !env.keyboard {
        return one(t("Klavye bekleniyor", "Waiting for a keyboard"));
    }
    match flow.page() {
        Page::Opening(false) => space(),
        Page::Opening(true) => one(t("Bağlanıyor", "Connecting")),
        Page::Nothing => row![one(state_word(RingState::Idle)), go_on(s, true)].width(FILL),
        Page::Sent { yes, .. } => one(answered(*yes)),
        Page::Said { .. } if flow.last.is_none() => {
            row![one(state_word(RingState::Failed)), go_on(s, true)].gap(20.0).width(FILL)
        }
        Page::Said { end: End::Bad, title, text, last } => {
            row![pair(both(title), both(text)), go_on(s, *last)].gap(20.0).width(FILL)
        }
        Page::Said { title, text, .. } => pair(both(title), both(text)),
        Page::Closed(c) => {
            let line = row![password_row(flow, c.locked.uid, &c.step, Words::default()), back(size)];
            col![closed(c, size), line.gap(24.0).width(FILL)].gap(12.0).width(FILL)
        }
        Page::Asking(a) => {
            let main = if a.step == Step::Hold {
                let (ready, held) = hold_state(env, a);
                let (title, detail) = hold_words(ready, held);
                let words = pair(title, detail);
                holding(a, ready, move || {
                    let cap = key_cap("Enter").medium().icon(Icon::Return).pressed(held);
                    let cap = stack([cap.node()]).height(54.0).opacity(if ready { 1.0 } else { 0.45 });
                    row![cap, words].gap(16.0).width(FILL)
                })
                .width(FILL)
            } else {
                password_row(flow, a.item.uid, &a.step, t("Bunun için gerekiyor.", "Needed for this."))
            };
            let both = row![main, no(size)].gap(24.0).width(FILL);
            col![waiting(flow, a, size), both].gap(12.0).width(FILL)
        }
    }
}

fn answered(yes: bool) -> Words {
    if yes { t("Onayladın", "Approved") } else { t("Vazgeçtin", "Refused") }
}

/// The word for the state while the session is locked.
fn closed(c: &Closed, size: f32) -> Node<Msg> {
    let word = match c.step {
        Step::Checking(_) => t("Parola denetleniyor", "Checking the password"),
        _ => t("Ekran kilitli", "The screen is locked"),
    };
    row![hale_ui::icon(Icon::Lock, size * 1.2, 1.8, Ink::Text), text(word).size(size).strong()].gap(size * 0.5)
}

/// The word for the state, and how many requests there are.
fn waiting<O: Outside>(flow: &Flow<O>, a: &Asking, size: f32) -> Node<Msg> {
    let word = match a.step {
        Step::Checking(_) => t("Parola denetleniyor", "Checking the password"),
        _ => state_word(RingState::Waiting),
    };
    let word = text(word).size(size).strong();
    let (now, all) = flow.count();
    if all < 2 {
        return word.into();
    }
    row![word, text(format!("{now} / {all}")).size(size).ink(Ink::Text2)].gap(12.0).items(Align::Baseline)
}

/// How it ended, in the middle of the ring.
fn done(title: Words, words: Words, sign: Option<Icon>, s: Sizes) -> Node<Msg> {
    let mut parts = Vec::new();
    if let Some(i) = sign {
        parts.push(hale_ui::icon(i, s.pick(72.0, 96.0), s.pick(5.0, 6.5), Ink::Text));
    }
    let bare = |w: Cow<'static, str>| w.strip_suffix('.').map(|s| Cow::from(s.to_owned())).unwrap_or(w);
    let title = t(bare(title.tr), bare(title.en));
    parts.push(heading(title).size(s.pick(26.0, 32.0)).center().width(s.inner));
    if !words.is_empty() {
        parts.push(text(words).size(s.pick(16.0, 18.0)).center().width(s.inner));
    }
    column(parts).gap(s.pick(10.0, 14.0)).items(Align::Center)
}

fn go_on(s: Sizes, back: bool) -> Node<Msg> {
    let words = if back { t("Masaüstüne dön", "Back to the desktop") } else { t("Devam", "Continue") };
    row![key_cap("Enter").medium().icon(Icon::Return), text(words).size(s.pick(16.0, 18.0)).strong()].gap(16.0)
}

/// Whether the key counts already, and whether it is held.
fn hold_state(env: &Env, a: &Asking) -> (bool, bool) {
    (env.read_to_end(read_id(&a.item)), env.held(hold_id(&a.item)) > 0.0)
}

fn hold_words(ready: bool, held: bool) -> (Words, Words) {
    match (ready, held) {
        (false, _) => (
            t("Önce sonuna kadar oku", "Read to the end first"),
            t("Devamı için aşağı oka bas.", "Press the down arrow for the rest."),
        ),
        (true, false) => (
            t("2 saniye basılı tut", "Hold for 2 seconds"),
            t("Halka kapanınca değişiklik yapılır.", "The change is made when the ring closes."),
        ),
        (true, true) => {
            (t("Basılı tut", "Keep holding"), t("Bırakırsan hiçbir şey değişmez.", "Let go and nothing changes."))
        }
    }
}

/// The key that approves: a picture of it that moves with the real one.
fn hold(env: &Env, a: &Asking, s: Sizes) -> Node<Msg> {
    let (ready, held) = hold_state(env, a);
    let (title, detail) = hold_words(ready, held);
    holding(a, ready, move || {
        let cap = key_cap("Enter").large().icon(Icon::Return).pressed(held);
        col![
            stack([cap.opacity(if ready { 1.0 } else { 0.4 })]).height(108.0),
            space().height(s.pick(16.0, 24.0)),
            heading(title).size(s.pick(26.0, 32.0)),
            space().height(6.0),
            text(detail).size(s.pick(16.0, 18.0)),
        ]
        .items(Align::Center)
    })
}

/// Turns the picture of the key into the key: only for what is on the screen, and only once it was read.
fn holding(a: &Asking, ready: bool, body: impl FnOnce() -> Node<Msg> + 'static) -> Node<Msg> {
    let approve = Msg::Approve { id: a.item.id.clone(), hash: a.item.hash.clone() };
    pressable(hold_id(&a.item), ready.then_some(approve), move |_| body()).main().hold(HOLD)
}

/// Esc, always there and always harmless.
fn no(size: f32) -> Node<Msg> {
    escape(size, t("Vazgeç", "Refuse"), t("Hiçbir şey değişmez.", "Nothing changes."))
}

/// Esc while the session is locked: what nobody has seen is not refused.
fn back(size: f32) -> Node<Msg> {
    escape(size, t("Geri dön", "Go back"), t("Hiçbir şey onaylanmaz.", "Nothing is approved."))
}

fn escape(size: f32, title: Words, detail: Words) -> Node<Msg> {
    let words = col![text(title).size(size).strong(), text(detail).size(size)];
    row![key_cap("Esc").medium(), words].gap(18.0)
}

/// The line for the password of this person, and whether there is anything on it to check. `why` stands
/// before the name of the account.
fn field_for<O: Outside>(flow: &Flow<O>, uid: u32, step: &Step, why: Words) -> (Node<Msg>, bool) {
    let account = flow.outside.account(uid).map(|n| plain::words(&n)).unwrap_or_default();
    let mut hint = why;
    if !account.is_empty() {
        let (tr, en) = (format!("{} Hesap: {account}", hint.tr), format!("{} Account: {account}", hint.en));
        hint = t(tr.trim_start().to_owned(), en.trim_start().to_owned());
    }
    let label = t("Parolan", "Your password");
    match step {
        Step::Password { typed, shown, wrong } => {
            let field = password(FIELD, label, typed, Msg::Typed)
                .reveal(*shown, Msg::Reveal)
                .hint(hint)
                .error(wrong.clone())
                .size(22.0)
                .on_submit(Msg::Submit)
                .autofocus();
            (field, !typed.is_empty())
        }
        Step::Checking(letters) => {
            // The same place and the same dots, but under another name nothing can be typed there.
            let dots = Secret::new("•".repeat(*letters));
            let dots = password("being checked", label, &dots, Msg::Typed).hint(hint).size(22.0);
            (part(|_| dots.into()).opacity(0.55), false)
        }
        Step::Hold => (space(), false),
    }
}

/// The password with the key beside it.
fn password_row<O: Outside>(flow: &Flow<O>, uid: u32, step: &Step, why: Words) -> Node<Msg> {
    let (field, ready) = field_for(flow, uid, step, why);
    let cap = key_cap("Enter").medium().icon(Icon::Return).opacity(if ready { 1.0 } else { 0.45 });
    row![field.width(FILL).max_width(360.0), cap].gap(20.0).width(FILL)
}

/// The password with words above it and the key below: why it is needed, and what the key does.
fn ask_password<O: Outside>(flow: &Flow<O>, uid: u32, step: &Step, words: (Words, Words), s: Sizes) -> Node<Msg> {
    let (field, ready) = field_for(flow, uid, step, Words::default());
    let go = row![key_cap("Enter").medium().icon(Icon::Return), text(words.1).size(s.pick(16.0, 18.0)).strong()];
    let go = go.gap(16.0).opacity(if ready { 1.0 } else { 0.45 });
    let lead = text(words.0).size(s.pick(15.0, 16.0));
    col![lead, field.width(s.pick(300.0, 360.0)), go].gap(s.pick(14.0, 20.0)).items(Align::Center)
}
