//! Every state of the screen as a picture, in both languages.

mod common;

use common::*;
use hale_approve::pam::Proof;
use hale_ui::{Code, Event, Lang};
use std::path::{Path, PathBuf};

/// Name of a state and how to get there.
type State = (&'static str, fn(&mut Screen));

const STATES: &[State] = &[
    ("01-ask", |s| s.pending(&[wifi()])),
    ("02-hold", |s| {
        s.pending(&[wifi()]);
        s.pass(600.0);
        s.stage.hold(Code::Enter);
        s.pass(1100.0);
    }),
    ("03-sent", |s| {
        s.pending(&[wifi()]);
        s.stage.hold(Code::Enter);
        s.pass(2100.0);
        s.stage.release(Code::Enter);
        s.pass(1300.0);
    }),
    ("04-approved", |s| {
        s.pending(&[wifi()]);
        s.stage.hold(Code::Enter);
        s.pass(2100.0);
        s.result("01WIFI", true, "Onayladın, yapılıyor.", "Approved, working on it.");
    }),
    ("05-refused", |s| {
        s.pending(&[wifi()]);
        s.pass(600.0);
        s.stage.press(Code::Escape);
        s.result("01WIFI", true, "Tamam, hiçbir şey değişmedi.", "All right, nothing was changed.");
    }),
    ("06-not-counted", |s| {
        s.pending(&[wifi()]);
        s.stage.hold(Code::Enter);
        s.pass(2100.0);
        s.result(
            "01WIFI",
            false,
            "Bu sırada bilgisayarda bir şey değişti. Yeniden bak.",
            "Something on the computer has changed in the meantime. Look again.",
        );
    }),
    ("07-changed", |s| {
        s.pending(&[wifi()]);
        s.pass(600.0);
        s.pending(&[altered(&wifi(), "h-new")]);
    }),
    ("08-expired", |s| {
        s.pending(&[wifi()]);
        s.pass(181_000.0);
    }),
    ("09-several", |s| {
        s.pending(&[upgrade(), script(), wifi()]);
        s.pass(600.0);
        s.stage.press(Code::Escape);
        s.result("01WIFI", true, "Tamam, hiçbir şey değişmedi.", "All right, nothing was changed.");
        s.pass(1400.0);
    }),
    ("10-password", |s| {
        s.pending(&[upgrade()]);
        s.pass(600.0);
    }),
    ("11-password-typed", |s| {
        s.pending(&[upgrade()]);
        s.pass(600.0);
        s.stage.write("gizli12");
        s.stage.event(Event::Caps(true));
        s.stage.event(Event::Layout("TR".into()));
        s.pass(300.0);
    }),
    ("12-password-checking", |s| {
        s.pending(&[upgrade()]);
        s.pass(600.0);
        s.stage.write("gizli12");
        s.stage.press(Code::Enter);
        s.pass(700.0);
    }),
    ("13-password-wrong", |s| {
        s.pending(&[upgrade()]);
        s.pass(600.0);
        s.stage.write("gizli12");
        s.stage.press(Code::Enter);
        s.checked("h-upgrade", Proof::Wrong);
        s.pass(300.0);
    }),
    ("26-caps-wrong", |s| {
        s.stage.event(Event::Caps(true));
        s.pending(&[upgrade()]);
        s.pass(600.0);
        s.stage.write("GIZLI12");
        s.stage.press(Code::Enter);
        s.checked("h-upgrade", Proof::Wrong);
        s.pass(300.0);
        assert!(s.stage.shows("Caps Lock"), "beside the wrong password");
    }),
    ("14-password-right", |s| {
        s.pending(&[upgrade()]);
        s.pass(600.0);
        s.stage.write("gizli12");
        s.stage.press(Code::Enter);
        s.checked("h-upgrade", Proof::Right);
        s.pass(300.0);
    }),
    ("15-long", |s| {
        s.pending(&[script()]);
        s.pass(600.0);
    }),
    ("16-long-read", |s| {
        s.pending(&[script()]);
        s.pass(600.0);
        (0..12).for_each(|_| s.stage.press(Code::PageDown));
    }),
    ("17-nothing", |s| s.pending(&[])),
    ("18-connecting", |s| s.pass(1500.0)),
    ("19-lost", |s| s.send(hale_approve::flow::Msg::Lost)),
    ("20-no-answer", |s| {
        s.pending(&[wifi()]);
        s.stage.hold(Code::Enter);
        s.pass(2100.0);
        s.send(hale_approve::flow::Msg::Lost);
    }),
    ("21-no-keyboard", |s| {
        s.pending(&[wifi()]);
        s.stage.event(Event::Keyboard(false));
    }),
    ("22-stranger", |s| s.pending(&[stranger(&wifi())])),
    ("22-through-memo", |s| {
        let mut item = wifi();
        item["asked"]["assistant"] = "Claude".into();
        s.pending(&[item]);
    }),
    ("23-locked", |s| {
        s.locked(1000, 2);
        s.pass(600.0);
    }),
    ("24-locked-checking", |s| {
        s.locked(1000, 1);
        s.pass(600.0);
        s.stage.write("gizli12");
        s.stage.press(Code::Enter);
        s.pass(700.0);
    }),
    ("25-rival", |s| {
        s.world.borrow_mut().ended = vec!["/home/deniz/.local/share/tutan/ekran-tutucu".into()];
        s.pending(&[wifi()]);
    }),
];

fn draw(state: &State, lang: Lang, (w, h, scale): (u32, u32, f32)) -> Screen {
    let mut s = Screen::new(lang, w, h, scale);
    state.1(&mut s);
    s.stage.settle();
    assert!(s.stage.is_consistent(), "{} leaves something behind", state.0);
    s
}

/// A folder for looking at pictures: `make pictures` sets it.
fn out() -> Option<PathBuf> {
    std::env::var_os("HALE_UI_OUT").map(|d| PathBuf::from(d).join("approve"))
}

fn kept(name: String) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pictures").join(name)
}

fn check(states: &[State], lang: Lang, size: (u32, u32, f32)) {
    let mut wrong = Vec::new();
    for state in states {
        let s = draw(state, lang, size);
        let name = format!("{}-{}-{}.png", state.0, size.0, lang.code());
        if let Some(out) = out() {
            s.stage.save(out.join(&name)).unwrap();
        }
        wrong.extend(s.stage.compare(kept(name)).err());
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const LAPTOP: (u32, u32, f32) = (1366, 768, 1.0);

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
    let pick = |names: &[&str]| -> Vec<State> { STATES.iter().filter(|s| names.contains(&s.0)).copied().collect() };
    check(&pick(&["01-ask", "11-password-typed", "22-stranger", "23-locked", "25-rival"]), Lang::Tr, (1920, 1080, 1.0));
    check(&pick(&["01-ask", "10-password"]), Lang::Tr, (1024, 768, 1.0));
    check(&pick(&["15-long", "10-password", "23-locked"]), Lang::Tr, (800, 600, 1.0));
    check(&pick(&["01-ask"]), Lang::Tr, (3840, 2160, 2.0));
    check(&pick(&["01-ask"]), Lang::Tr, (1080, 1920, 1.25));
}
