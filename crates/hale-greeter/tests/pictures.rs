//! Every state of the login screen as a picture, in both languages.

mod common;

use common::*;
use hale_greeter::{
    system::Battery,
    wire::{Reply, Style, Trouble},
};
use hale_ui::{Code, Event, Lang, Mood};
use std::path::{Path, PathBuf};

/// Name of a state and how to get there.
type State = (&'static str, fn(&mut Login));

const STATES: &[State] = &[
    ("01-boot", |_| {}),
    ("02-rising", |l| {
        l.open();
        l.pass(130.0);
    }),
    ("03-password", |l| l.ready()),
    ("04-typed", |l| {
        l.ready();
        l.stage.write("gizlişifre");
        l.pass(300.0);
    }),
    ("05-shown", |l| {
        l.ready();
        l.stage.write("çok gizli şifre");
        l.stage.click("show");
        l.pass(300.0);
    }),
    ("06-checking", |l| {
        l.ready();
        l.stage.write("gizli");
        l.stage.press(Code::Enter);
        l.pass(500.0);
    }),
    ("07-wrong", |l| {
        l.ready();
        l.stage.write("gizli");
        l.stage.press(Code::Enter);
        l.refuse();
        l.pass(300.0);
    }),
    ("08-caps", |l| {
        l.ready();
        l.stage.event(Event::Caps(true));
        l.stage.write("GIZ");
        l.pass(300.0);
    }),
    ("21-caps-wrong", |l| {
        l.ready();
        l.stage.event(Event::Caps(true));
        l.stage.write("GIZLI");
        l.stage.press(Code::Enter);
        l.refuse();
        l.pass(300.0);
    }),
    ("09-people", |l| {
        l.ready();
        l.stage.click("others");
        l.pass(500.0);
    }),
    ("10-name", |l| {
        l.ready();
        l.stage.click("others");
        l.pass(300.0);
        l.stage.click("person 3");
        l.stage.write("misafir");
        l.pass(500.0);
    }),
    ("11-code", |l| {
        l.ready();
        l.stage.write("gizli");
        l.stage.press(Code::Enter);
        l.ask(Style::Visible, "Verification code: ");
        l.stage.write("493 027");
        l.pass(300.0);
    }),
    ("12-finger", |l| {
        l.say(Reply::Success);
        l.ask(Style::Info, "Place your finger on the fingerprint reader");
        l.pass(800.0);
    }),
    ("13-long-question", |l| {
        l.ready();
        l.stage.write("gizli");
        l.stage.press(Code::Enter);
        l.ask(
            Style::Secret,
            "Güvenlik anahtarının üstündeki düğmeye bas ve ekranında görünen sekiz haneli sayıyı buraya yaz: ",
        );
        l.pass(300.0);
    }),
    ("14-expired", |l| {
        l.ready();
        l.stage.write("gizli");
        l.stage.press(Code::Enter);
        let description = "pam_acct_mgmt: NEW_AUTHTOK_REQD".to_owned();
        l.say(Reply::Error { error_type: Trouble::Error, description });
        l.pass(300.0);
    }),
    ("15-locked", |l| {
        l.ready();
        l.stage.write("gizli");
        l.stage.press(Code::Enter);
        l.refuse();
        l.say(Reply::Success);
        l.ask(Style::Info, "The account is locked due to 3 failed logins.");
        l.ask(Style::Info, "(10 minutes left to unlock)");
        l.world.borrow_mut().battery = Some(Battery { percent: 9, plugged: false });
        l.pass(11_000.0);
    }),
    ("16-warning", |l| {
        l.ready();
        l.stage.write("gizli");
        l.stage.press(Code::Enter);
        l.ask(Style::Info, "Warning: your password will expire in 5 days.");
        l.say(Reply::Success);
        l.pass(300.0);
    }),
    ("17-no-password", |l| {
        l.say(Reply::Success);
        l.say(Reply::Success);
        l.pass(800.0);
    }),
    ("18-opening", |l| {
        l.ready();
        l.stage.write("gizli");
        l.stage.press(Code::Enter);
        l.say(Reply::Success);
        l.say(Reply::Success);
        l.pass(460.0);
    }),
    ("18-opening-day", |l| {
        l.world.borrow_mut().mood = Mood::Day;
        l.ready();
        l.stage.write("gizli");
        l.stage.press(Code::Enter);
        l.say(Reply::Success);
        l.say(Reply::Success);
        l.pass(460.0);
    }),
    ("19-no-keyboard", |l| {
        l.ready();
        l.stage.event(Event::Keyboard(false));
    }),
    ("20-refused", |l| {
        l.world.borrow_mut().refuses = true;
        l.world.borrow_mut().battery = Some(Battery { percent: 64, plugged: true });
        l.ready();
        l.stage.click("off");
        std::thread::sleep(std::time::Duration::from_millis(50));
        l.pass(11_000.0);
    }),
    ("22-face", |l| {
        l.ready();
        l.face(FACE);
    }),
    ("23-face-checking", |l| {
        l.ready();
        l.face(FACE);
        l.stage.write("gizli");
        l.stage.press(Code::Enter);
        l.pass(500.0);
    }),
    ("24-face-wrong", |l| {
        l.ready();
        l.face(FACE);
        l.stage.write("gizli");
        l.stage.press(Code::Enter);
        l.refuse();
        l.pass(300.0);
    }),
];

/// One of the pictures of the brand, made small.
const FACE: &[u8] = include_bytes!("face.png");

fn draw(state: &State, lang: Lang, size: Size) -> Login {
    let mut l = Login::new(lang, size);
    state.1(&mut l);
    assert!(l.stage.is_consistent(), "{} leaves something behind", state.0);
    l
}

/// A folder for looking at pictures: `make pictures` sets it.
fn out() -> Option<PathBuf> {
    std::env::var_os("HALE_UI_OUT").map(|d| PathBuf::from(d).join("greeter"))
}

fn kept(name: String) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pictures").join(name)
}

fn check(states: &[State], lang: Lang, size: Size) {
    let mut wrong = Vec::new();
    for state in states {
        let l = draw(state, lang, size);
        let name = format!("{}-{}-{}.png", state.0, size.0, lang.code());
        if let Some(out) = out() {
            l.stage.save(out.join(&name)).unwrap();
        }
        wrong.extend(l.stage.compare(kept(name)).err());
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const LAPTOP: Size = (1366, 768, 1.0);
const DESK: Size = (1920, 1080, 1.0);
const SHARP: Size = (2560, 1440, 1.25);

fn pick(names: &[&str]) -> Vec<State> {
    STATES.iter().filter(|s| names.iter().any(|n| s.0.starts_with(n))).copied().collect()
}

#[test]
fn every_state_looks_as_it_should_in_turkish() {
    check(STATES, Lang::Tr, LAPTOP);
}

#[test]
fn every_state_looks_as_it_should_in_english() {
    check(STATES, Lang::En, LAPTOP);
}

#[test]
fn it_looks_as_it_should_on_other_screens() {
    check(&pick(&["01", "02", "03", "04", "07", "09", "18"]), Lang::Tr, DESK);
    check(&pick(&["04", "09", "22"]), Lang::En, DESK);
    check(&pick(&["01", "04", "09", "13", "22"]), Lang::Tr, SHARP);
    check(&pick(&["07"]), Lang::En, SHARP);
    check(&pick(&["04", "09"]), Lang::Tr, (800, 600, 1.0));
    check(&pick(&["04"]), Lang::Tr, (1080, 1920, 1.25));
    check(&pick(&["04"]), Lang::Tr, (3440, 1440, 1.0));
    check(&pick(&["04", "07", "13"]), Lang::Tr, (1024, 768, 1.0));
    check(&pick(&["04"]), Lang::En, (3840, 2160, 2.0));
}

/// Draws every state at the sizes that people have, only for looking at them.
#[test]
fn all_of_them_for_looking() {
    let Some(out) = out().filter(|_| std::env::var_os("HALE_UI_ALL").is_some()) else { return };
    for lang in [Lang::Tr, Lang::En] {
        for size in [(1024, 768, 1.0), (1920, 1080, 1.0), (3840, 2160, 2.0)] {
            for state in STATES {
                let name = format!("{}-{}-{}.png", state.0, size.0, lang.code());
                draw(state, lang, size).stage.save(out.join(name)).unwrap();
            }
        }
    }
}
