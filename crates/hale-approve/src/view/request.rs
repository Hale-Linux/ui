//! The left side: what is asked, in words.

use super::read_id;
use crate::{
    flow::{Flow, Msg, Outside, Page, Step},
    plain,
    wire::{Asked, Pending, Row},
};
use hale_ui::{Text, prelude::*};

/// Sizes of a title, from the largest down.
const TITLES: [f32; 5] = [62.0, 44.0, 32.0, 26.0, 22.0];

/// What it is about, with a title of this size. Above it stands which program was in the way, if one was.
pub(super) fn left<O: Outside + 'static>(flow: &Flow<O>, env: &Env, size: f32) -> Node<Msg> {
    let ended = flow.outside.ended();
    if ended.is_empty() {
        return page(flow, env, size);
    }
    let what = match ended.len() {
        1 => t(
            "Bir program ekranı tutuyordu ve kapatıldı:",
            "A program was holding on to the screen and has been closed:",
        ),
        _ => t(
            "Birkaç program ekranı tutuyordu ve kapatıldı:",
            "Some programs were holding on to the screen and have been closed:",
        ),
    };
    let notice = col![text(what).size(env.pick(14.0, 16.0)).strong(), exactly(env, &ended.join("\n"))].gap(6.0);
    col![notice.width(FILL), page(flow, env, size).width(FILL).height(FILL)].gap(env.pick(16.0, 28.0))
}

fn page<O: Outside + 'static>(flow: &Flow<O>, env: &Env, size: f32) -> Node<Msg> {
    if !env.keyboard {
        return headline(
            t("Klavye bulunamadı", "No keyboard found"),
            t(
                "Burada yalnızca bilgisayara bağlı bir klavye onay verebilir. Bluetooth klavyenin bağlanması birkaç saniye sürebilir: bir tuşuna bas. Programların kullandığı ya da yazabildiği klavyeler sayılmaz. Klavye bulunmazsa birazdan masaüstüne dönülür.",
                "Only a keyboard connected to the computer can approve anything here. A Bluetooth keyboard may take a few seconds to connect: press one of its keys. Keyboards that programs use or can write to do not count. Without a keyboard the desktop comes back in a moment.",
            ),
            size,
        );
    }
    match (flow.page(), &flow.last) {
        (Page::Closed(c), _) => {
            let n = c.locked.count;
            let count = match n {
                1 => t("1 istek bekliyor", "1 request is waiting"),
                _ => t(format!("{n} istek bekliyor"), format!("{n} requests are waiting")),
            };
            let detail = t(
                "Ekranın kilitli. Ne istendiği, parolanı yazınca burada görünür.",
                "Your screen is locked. Type your password to see what was asked.",
            );
            headline(count, detail, size)
        }
        (Page::Asking(a), _) => {
            let typing = matches!(a.step, Step::Password { .. });
            request(flow, env, &a.item, a.changed, !typing, size)
        }
        (Page::Sent { .. } | Page::Said { .. }, Some(item)) => request(flow, env, item, false, false, size),
        (Page::Said { title, text, .. }, None) => headline(title.clone(), text.clone(), size),
        (Page::Nothing, _) => headline(
            t("Bekleyen bir onay yok", "Nothing is waiting for you"),
            t(
                "Bir değişiklik onayını istediğinde burada görürsün. Bu ekranı istediğin zaman Ctrl+Alt+Shift+Esc ile açabilirsin.",
                "When a change needs your approval you will see it here. Ctrl+Alt+Shift+Esc opens this screen at any time.",
            ),
            size,
        ),
        (Page::Opening(true), _) => headline(
            t("Sisteme bağlanıyor", "Connecting to the system"),
            t("Bu birkaç saniye sürebilir.", "This can take a few seconds."),
            size,
        ),
        _ => space(),
    }
}

fn headline(title: Words, detail: Words, size: f32) -> Node<Msg> {
    let below = if size > 32.0 { 18.0 } else { 16.0 };
    col![heading(title).size(size), text(detail).size(below).max_width(620.0)].gap(size * 0.4)
}

fn request<O: Outside>(flow: &Flow<O>, env: &Env, item: &Pending, changed: bool, first: bool, size: f32) -> Node<Msg> {
    let title = both(&item.title);
    // Long titles get smaller letters before anything is cut.
    let letters = title.get(env.lang).chars().count();
    let step = TITLES.iter().position(|v| *v <= size).unwrap_or(0);
    let step = step + usize::from(letters > 48) + usize::from(letters > 96);
    let title = heading(title).size(TITLES[step.min(4)]).lines(4);

    let mut lines: Vec<Node<Msg>> = item.rows.iter().map(|r| detail(env, r)).collect();
    lines.push(asked(flow, env, item));
    let undo = match (both(&item.undo.text), item.undo.possible) {
        (words, _) if !words.is_empty() => words,
        (_, true) => t("Evet.", "Yes."),
        (_, false) => t("Hayır.", "No."),
    };
    lines.push(line(env, t("Geri alınır mı", "Can it be undone"), [value(env, undo).into()]));
    let mut table = scroll(read_id(item), column(lines).width(FILL).pad_each(0.0, 0.0, 14.0, 0.0));
    if first {
        table = table.autofocus();
    }
    col![intro(item, changed), space().height(4.0), title, space().height(size * 0.45), table]
}

fn intro(item: &Pending, changed: bool) -> Node<Msg> {
    if changed {
        let words = t("İstek az önce değişti. Yeniden oku.", "The request has just changed. Read it again.");
        return row![hale_ui::icon(Icon::Restart, 20.0, 1.8, Ink::Text), text(words).strong()].gap(8.0);
    }
    let who = plain::words(&item.asked.who);
    if let Some(assistant) = through_memo(&item.asked) {
        let words = t(format!("{assistant} istiyor, Memo üzerinden."), format!("{assistant} asks, through Memo."));
        return text(words).into();
    }
    if item.asked.known && !who.is_empty() {
        return text(t(format!("{who} onayını istiyor."), format!("{who} asks for your approval."))).into();
    }
    let stranger = if who.is_empty() {
        t("Tanınmayan bir program onayını istiyor.", "An unknown program asks for your approval.")
    } else {
        t(
            format!("Tanınmayan bir program onayını istiyor: {who}"),
            format!("An unknown program asks for your approval: {who}"),
        )
    };
    text(stranger).strong().into()
}

/// The other assistant for which Memo asks. Nobody but Memo itself can speak for one.
fn through_memo(asked: &Asked) -> Option<String> {
    let name = plain::name(&asked.assistant);
    (asked.known && plain::words(&asked.who) == "Memo" && !name.is_empty()).then_some(name)
}

/// Words from outside, with nothing hidden in them.
pub(super) fn both(words: &Words) -> Words {
    t(plain::words(&words.tr), plain::words(&words.en))
}

fn value(env: &Env, words: Words) -> Text {
    text(words).size(env.pick(16.0, 18.0))
}

/// One line of the table: what it is about, and the words.
fn line(env: &Env, label: Words, content: impl IntoIterator<Item = Node<Msg>>) -> Node<Msg> {
    let (size, wide) = if env.width < 900.0 { (15.0, 116.0) } else { (env.pick(16.0, 18.0), env.pick(148.0, 168.0)) };
    let label = text(label).size(size).strong().width(wide).pad_each(0.0, 0.0, 12.0, 0.0);
    let by = env.pick(11.0, 17.0);
    let both = row([label, column(content).gap(8.0).width(FILL)]).items(Align::Start);
    col![rule(), both.width(FILL).pad_each(0.0, by, 0.0, by)].width(FILL)
}

/// A path, a setting, a command: exactly as it is.
fn exactly(env: &Env, code: &str) -> Node<Msg> {
    let code = text(plain::code(code)).mono().size(env.pick(14.0, 16.0)).width(FILL);
    let bar = space().width(3.0).height(FILL).back(Ink::Text);
    stack([bar, code.pad_each(16.0, 0.0, 0.0, 0.0)]).width(FILL)
}

fn detail(env: &Env, r: &Row) -> Node<Msg> {
    let mut content = Vec::new();
    if !r.text.is_empty() {
        content.push(value(env, both(&r.text)).into());
    }
    if let Some(code) = r.code.as_deref().filter(|c| !c.is_empty()) {
        content.push(exactly(env, code));
    }
    line(env, both(&r.label), content)
}

/// Who asked, and why. A name stands alone only when the system service has verified it. The reason is what
/// the program says about itself, and is called that.
fn asked<O: Outside>(flow: &Flow<O>, env: &Env, item: &Pending) -> Node<Msg> {
    let (hour, minute) = flow.outside.clock(item.created);
    let asked = &item.asked;
    let (who, quote, account) = (plain::words(&asked.who), plain::words(&asked.quote), plain::words(&asked.account));
    let known = asked.known && !who.is_empty();
    let memo = known && who == "Memo";
    let name = if let Some(assistant) = through_memo(asked) {
        t(format!("{assistant}, Memo üzerinden"), format!("{assistant}, through Memo"))
    } else if known {
        who.into()
    } else if who.is_empty() {
        t("Tanınmayan program", "Unknown program")
    } else {
        t(format!("{who} (tanınmayan program)"), format!("{who} (unknown program)"))
    };
    let mut when = t(format!(", saat {hour:02}:{minute:02}"), format!(", at {hour:02}:{minute:02}"));
    if !account.is_empty() {
        when = t(format!("{}, hesap:\u{a0}{account}", when.tr), format!("{}, account:\u{a0}{account}", when.en));
    }
    let first = value(env, name).strong().span(when, Some(Face::Text), None);
    let reason = (!quote.is_empty()).then(|| {
        let from = if memo {
            t("Memo’nun verdiği gerekçe: ", "The reason Memo gave: ")
        } else {
            t("Programın verdiği gerekçe: ", "The reason the program gave: ")
        };
        value(env, from).span(format!("“{quote}”"), Some(Face::Text), None).into()
    });
    let place = (!known && !asked.path.is_empty()).then(|| exactly(env, &asked.path));
    line(env, t("Kim istedi", "Who asked"), [first.into()].into_iter().chain(place).chain(reason))
}
