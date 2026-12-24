//! What happens in the window, step by step.

mod common;

use common::*;
use hale_auth::{helper::Heard, order::Outcome};
use hale_ui::{Code, Event, Lang, Mods};

const SCREEN: Size = (1366, 768, 1.0);

#[test]
fn the_right_password_is_granted() {
    let mut w = Prompt::new(Lang::Tr, SCREEN, order("org.freedesktop.systemd1.manage-units"));
    assert_eq!(w.talks(), ["deniz"]);
    w.asks("Password: ");
    assert!(w.stage.focused("answer"));
    w.stage.write("gizli şifre");
    assert!(!w.stage.shows("gizli"), "a password is never shown by itself");
    w.stage.press(Code::Enter);
    assert_eq!(w.answers(), ["gizli şifre"]);
    assert!(w.told().is_empty());
    w.hear(Heard::Over(true));
    assert_eq!(w.told(), [Outcome::Granted]);
    w.stage.advance(400.0);
    assert_eq!((w.stage.ended(), w.told().len()), (Some(0), 1));
}

#[test]
fn a_wrong_password_is_said_and_asked_for_again() {
    let mut w = Prompt::new(Lang::En, SCREEN, order("org.freedesktop.systemd1.manage-units"));
    w.asks("Password: ");
    w.stage.write("wrong");
    w.stage.press(Code::Enter);
    w.hear(Heard::Over(false));
    assert!(w.stage.shows("Wrong password") && w.told().is_empty() && w.stage.ended().is_none());
    assert_eq!(w.talks(), ["deniz", "deniz"], "a new conversation");
    // Typing goes on before the helper has asked again.
    w.stage.write("right");
    assert!(!w.stage.shows("Wrong password"));
    w.stage.press(Code::Enter);
    w.answers();
    w.asks("Password: ");
    assert_eq!(w.answers(), ["right"]);
    w.hear(Heard::Over(true));
    assert_eq!(w.told(), [Outcome::Granted]);
}

#[test]
fn caps_lock_is_told_beside_a_refused_password() {
    let mut w = Prompt::new(Lang::Tr, SCREEN, order("org.freedesktop.systemd1.manage-units"));
    w.stage.event(Event::Caps(true));
    w.asks("Password: ");
    assert!(w.stage.shows("Caps Lock açık"), "it was on before the window came");
    w.stage.write("GIZLI");
    w.stage.press(Code::Enter);
    w.hear(Heard::Over(false));
    assert!(w.stage.shows("Parola yanlış") && w.stage.shows("Caps Lock açık"));
    w.stage.event(Event::Caps(false));
    assert!(w.stage.shows("Parola yanlış") && !w.stage.shows("Caps Lock"));
}

#[test]
fn escape_refuses_but_not_with_ctrl_and_alt() {
    let mut w = Prompt::new(Lang::Tr, SCREEN, order("org.freedesktop.login1.reboot"));
    w.asks("Password: ");
    w.stage.write("gizli");
    let approval = Mods { ctrl: true, alt: true, shift: true, ..Mods::default() };
    w.stage.press_with(Code::Escape, approval);
    assert!(w.told().is_empty(), "Ctrl+Alt+Shift+Esc is for the approval screen");
    w.stage.press(Code::Escape);
    assert_eq!(w.told(), [Outcome::Refused]);
    w.stage.press(Code::Enter);
    w.stage.advance(400.0);
    assert_eq!((w.stage.ended(), w.told().len()), (Some(1), 1), "nothing can change its mind");
    assert!(w.answers().is_empty(), "the password went nowhere");
}

#[test]
fn a_question_that_is_taken_back_goes_away() {
    let mut w = Prompt::new(Lang::Tr, SCREEN, order("org.freedesktop.login1.reboot"));
    w.asks("Password: ");
    w.taken_back();
    w.stage.advance(400.0);
    assert_eq!((w.told(), w.stage.ended()), (vec![Outcome::Refused], Some(1)));
}

#[test]
fn a_password_is_not_sent_to_another_question() {
    let mut w = Prompt::new(Lang::Tr, SCREEN, order("org.freedesktop.login1.reboot"));
    w.stage.write("gizli");
    w.stage.press(Code::Enter);
    w.asks("Verification code: ");
    assert!(w.answers().is_empty() && w.stage.shows("Doğrulama kodu"));
    w.stage.write("4711");
    w.stage.press(Code::Enter);
    assert_eq!(w.answers(), ["4711"]);
}

#[test]
fn without_a_helper_enter_tries_again() {
    let mut w = Prompt::without_helper(Lang::Tr, SCREEN, order("org.freedesktop.login1.reboot"));
    assert!(w.stage.shows("Parola denetlenemiyor"));
    w.stage.write("gizli");
    w.stage.press(Code::Enter);
    assert!(w.stage.shows("Parola denetlenemiyor") && w.told().is_empty());
    assert_eq!(w.talks().len(), 2);
}

#[test]
fn somebody_who_is_no_administrator_can_ask_one() {
    let mut w = Prompt::with(Lang::Tr, SCREEN, order("org.freedesktop.systemd1.manage-units"), admins(), None, true);
    w.asks("Password: ");
    assert!(w.stage.shows("Yönetici: Zeynep Işık"));
    w.stage.write("yarım");
    assert!(w.stage.click("person"));
    assert_eq!(w.talks(), ["zeynep", "cinar"]);
    w.asks("Password: ");
    w.stage.write("tam");
    w.stage.press(Code::Enter);
    assert_eq!(w.answers(), ["tam"], "what was typed for the other one is gone");
}

#[test]
fn it_says_who_asks_and_for_what() {
    let mut o = order("org.freedesktop.systemd1.manage-units");
    o.details.push(("unit".into(), "cups.service".into()));
    o.details.push(("verb".into(), "restart".into()));
    let mut w = Prompt::new(Lang::Tr, SCREEN, o);
    assert!(w.stage.shows("Alacritty") && w.stage.shows("cups"), "{:?}", w.stage.words());
    assert!(!w.stage.shows("org.freedesktop.systemd1.manage-units"));
    assert!(w.stage.click("details"));
    w.stage.advance(300.0);
    assert!(w.stage.shows("org.freedesktop.systemd1.manage-units"), "{:?}", w.stage.words());
}
