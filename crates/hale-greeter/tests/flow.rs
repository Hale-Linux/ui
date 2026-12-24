//! What happens on the login screen, step by step.

mod common;

use common::*;
use hale_greeter::{
    system::Power,
    wire::{Reply, Request, Style, Trouble},
};
use hale_ui::{Code, Event, Lang, Secret};

const SCREEN: Size = (1366, 768, 1.0);

fn secret(words: &str) -> Request {
    Request::Answer(Some(Secret::new(words.into())))
}

#[test]
fn the_right_password_opens_the_desktop() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    assert_eq!(l.requests(), [Request::Cancel, Request::Create("deniz".into())]);
    l.ready();
    assert!(l.stage.shows("Deniz Kaya") && l.stage.shows("Parola") && l.stage.focused("answer"));
    l.stage.write("gizli şifre");
    assert!(!l.stage.shows("gizli"), "a password is never shown by itself");
    l.stage.press(Code::Enter);
    assert_eq!(l.requests(), [secret("gizli şifre")]);
    l.say(Reply::Success);
    let [Request::Start { cmd, env }] = &l.requests()[..] else { panic!("the desktop was not started") };
    assert_eq!(cmd.join(" "), "/usr/libexec/hale/hale-greeter --session plasma");
    assert!(env.contains(&"XDG_SESSION_TYPE=wayland".to_owned()));
    assert_eq!(l.stage.ended(), None);
    l.say(Reply::Success);
    assert_eq!(l.world.borrow().remembered.as_deref(), Some("deniz"));
    l.pass(200.0);
    assert!(l.stage.ended().is_none());
    l.pass(250.0);
    // Nothing but the sign is left when the desktop takes over.
    assert!(!l.stage.shows("Deniz Kaya") && !l.stage.shows("Parola"), "{:?}", l.stage.words());
    assert!(l.stage.words().is_empty(), "{:?}", l.stage.words());
    l.pass(350.0);
    assert_eq!(l.stage.ended(), Some(0));
}

#[test]
fn a_wrong_password_is_said_and_asked_for_again() {
    let mut l = Login::new(Lang::En, SCREEN);
    l.ready();
    l.stage.write("wrong");
    l.stage.press(Code::Enter);
    l.requests();
    l.refuse();
    assert!(l.stage.shows("Wrong password") && l.stage.focused("answer"));
    assert_eq!(l.requests(), [Request::Cancel, Request::Create("deniz".into())]);
    // Typing goes on before PAM has asked again, and nothing gets lost.
    l.stage.write("right");
    assert!(!l.stage.shows("Wrong password"));
    l.stage.press(Code::Enter);
    assert_eq!(l.requests(), []);
    l.open();
    assert_eq!(l.requests(), [secret("right")]);
}

#[test]
fn caps_lock_is_told_beside_a_refused_password() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    l.stage.event(Event::Caps(true));
    l.ready();
    assert!(l.stage.shows("Caps Lock açık"), "it was on before the screen came");
    l.stage.write("GIZLI");
    l.stage.press(Code::Enter);
    l.refuse();
    assert!(l.stage.shows("Parola doğru değil") && l.stage.shows("Caps Lock açık"));
    l.stage.event(Event::Caps(false));
    assert!(l.stage.shows("Parola doğru değil") && !l.stage.shows("Caps Lock"));
}

#[test]
fn a_code_is_asked_for_after_the_password() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    l.ready();
    l.stage.write("gizli");
    l.stage.press(Code::Enter);
    l.requests();
    l.ask(Style::Visible, "Verification code: ");
    assert!(l.stage.shows("Doğrulama kodu"));
    l.stage.write("123456");
    assert!(l.stage.shows("123456"));
    l.stage.press(Code::Enter);
    assert_eq!(l.requests(), [secret("123456")]);
    l.refuse();
    assert!(l.stage.shows("Yanıt kabul edilmedi"));
}

#[test]
fn a_password_is_not_sent_to_another_question() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    l.pass(700.0);
    l.requests();
    l.stage.write("gizli");
    l.stage.press(Code::Enter);
    l.say(Reply::Success);
    l.ask(Style::Secret, "Verification code: ");
    assert_eq!(l.requests(), [], "the code was not typed yet");
    l.stage.write("4711");
    l.stage.press(Code::Enter);
    assert_eq!(l.requests(), [secret("4711")]);
    l.ask(Style::Secret, "Password: ");
    assert_eq!(l.requests(), [secret("gizli")]);
}

#[test]
fn what_pam_tells_is_shown_and_answered() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    l.pass(700.0);
    l.requests();
    l.say(Reply::Success);
    l.ask(Style::Info, "Place your right index finger on the fingerprint reader");
    assert!(l.stage.shows("Parmağını okuyucuya koy"));
    assert_eq!(l.requests(), [Request::Answer(None)]);
    // The finger was right: PAM asks nothing, and what it said needs no reader any more.
    l.ask(Style::Error, "Verification timed out");
    assert_eq!(l.requests(), [Request::Answer(None)]);
    l.ask(Style::Secret, "Password: ");
    l.stage.write("gizli");
    l.stage.press(Code::Enter);
    l.requests();
    l.ask(Style::Info, "Warning: your password will expire in 5 days.");
    l.requests();
    l.say(Reply::Success);
    assert!(l.stage.shows("Parolanın süresi 5 gün sonra doluyor"));
    assert_eq!(l.requests(), [], "there is something to read first");
    l.stage.press(Code::Enter);
    assert!(matches!(l.requests()[..], [Request::Start { .. }]));
}

#[test]
fn nobody_has_to_press_enter_for_ever() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    l.ready();
    l.stage.write("gizli");
    l.stage.press(Code::Enter);
    l.ask(Style::Info, "Welcome back");
    l.requests();
    l.say(Reply::Success);
    l.pass(8100.0);
    assert!(matches!(l.requests()[..], [Request::Start { .. }]));
}

#[test]
fn an_account_without_a_password_does_not_open_by_itself() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    l.requests();
    l.say(Reply::Success);
    l.say(Reply::Success);
    l.pass(20_000.0);
    assert_eq!(l.requests(), []);
    assert!(l.stage.shows("Parola gerekmiyor"));
    l.stage.press(Code::Enter);
    assert!(matches!(l.requests()[..], [Request::Start { .. }]));
}

#[test]
fn another_person_can_be_chosen() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    l.ready();
    l.stage.write("yarım");
    assert!(l.stage.click("others"));
    l.pass(400.0);
    assert!(l.stage.shows("Çınar Yıldız") && l.stage.shows("Işıl Şahin") && l.stage.focused("person 1"));
    l.stage.press(Code::Down);
    assert!(l.stage.focused("person 2"));
    l.stage.press(Code::Enter);
    assert_eq!(l.requests(), [Request::Cancel, Request::Create("isik".into())]);
    l.pass(300.0);
    assert!(l.stage.shows("Işıl Şahin") && !l.stage.shows("Çınar Yıldız") && l.stage.focused("answer"));
    // The half-typed password of the first person is gone.
    l.open();
    l.stage.write("onun");
    l.stage.press(Code::Enter);
    assert_eq!(l.requests(), [secret("onun")]);
}

#[test]
fn somebody_who_is_not_listed_writes_their_name() {
    let mut l = Login::with(Lang::Tr, SCREEN, Vec::new(), None);
    l.pass(700.0);
    assert_eq!(l.requests(), []);
    assert!(l.stage.shows("Kullanıcı adı"));
    l.stage.write("bad name");
    l.stage.press(Code::Enter);
    assert!(l.stage.shows("Bu bir kullanıcı adı değil"));
    (0..8).for_each(|_| l.stage.press(Code::Backspace));
    l.stage.write("misafir");
    l.stage.press(Code::Enter);
    assert_eq!(l.requests().last(), Some(&Request::Create("misafir".into())));
    l.say(Reply::Success);
    l.say(Reply::Success);
    l.requests();
    l.ask(Style::Secret, "Password: ");
    l.pass(100.0);
}

#[test]
fn a_computer_with_several_people_asks_who_it_is() {
    let mut l = Login::with(Lang::En, SCREEN, family(), None);
    assert_eq!(l.requests(), []);
    l.pass(700.0);
    assert!(l.stage.shows("Who is logging in?") && l.stage.focused("person 0"));
    l.stage.press(Code::Enter);
    assert_eq!(l.requests().last(), Some(&Request::Create("cinar".into())));
}

#[test]
fn a_locked_account_is_explained_once() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    l.ready();
    l.stage.write("a");
    l.stage.press(Code::Enter);
    l.refuse();
    l.requests();
    l.say(Reply::Success);
    l.ask(Style::Info, "The account is locked due to 3 failed logins.");
    l.ask(Style::Info, "(10 minutes left to unlock)");
    assert!(l.stage.shows("Parola doğru değil") && l.stage.shows("10 dakika sonra yeniden dene"));
    l.requests();
    l.refuse();
    assert_eq!(l.requests(), [], "it does not ask again by itself for ever");
    l.stage.write("b");
    l.stage.press(Code::Enter);
    assert_eq!(l.requests(), [Request::Cancel, Request::Create("deniz".into())]);
}

#[test]
fn trouble_is_said_and_enter_tries_again() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    l.ready();
    l.stage.write("gizli");
    l.stage.press(Code::Enter);
    let description = "pam_acct_mgmt: NEW_AUTHTOK_REQD".to_owned();
    l.say(Reply::Error { error_type: Trouble::Error, description });
    assert!(l.stage.shows("Parolanın süresi dolmuş"));
    l.requests();
    l.stage.write("gizli");
    l.stage.press(Code::Enter);
    assert_eq!(l.requests(), [Request::Cancel, Request::Create("deniz".into())]);
    l.open();
    assert_eq!(l.requests(), [secret("gizli")]);
}

#[test]
fn the_foot_has_its_words() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    l.ready();
    assert!(l.stage.shows("Pil %76") && l.stage.shows("Türkçe Q"));
    l.stage.click("layout");
    assert!(l.stage.shows("Türkçe F") && l.stage.focused("answer"));
    l.stage.event(Event::Caps(true));
    assert!(l.stage.shows("Caps Lock açık"));
    l.stage.click("restart");
    assert_eq!(l.world.borrow().powered, [Power::Restart]);
    std::thread::sleep(std::time::Duration::from_millis(50));
    l.pass(600.0);
    assert!(l.stage.shows("Yeniden başlatılıyor"));
}

#[test]
fn a_refused_shutdown_is_explained() {
    let mut l = Login::new(Lang::En, SCREEN);
    l.ready();
    l.world.borrow_mut().refuses = true;
    l.stage.click("off");
    std::thread::sleep(std::time::Duration::from_millis(50));
    l.pass(100.0);
    assert!(l.stage.shows("somebody else is still logged in"));
}

#[test]
fn escape_wipes_what_was_typed() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    l.ready();
    l.stage.write("yanlış");
    l.stage.press(Code::Escape);
    l.stage.write("doğru");
    l.stage.press(Code::Enter);
    assert_eq!(l.requests(), [secret("doğru")]);
}

#[test]
fn a_picture_belongs_to_its_person() {
    let mut l = Login::new(Lang::Tr, SCREEN);
    let file = include_bytes!("face.png").to_vec();
    l.world.borrow_mut().face = Some(("isik".into(), file));
    l.ready();
    let without = l.stage.pixels().to_vec();
    // Somebody else has no picture: everything is as it was.
    l.face(b"\x89PNG but broken");
    assert_eq!(l.stage.pixels(), without);
    l.stage.click("others");
    l.pass(300.0);
    l.stage.click("person 2");
    std::thread::sleep(std::time::Duration::from_millis(300));
    l.pass(400.0);
    assert!(l.stage.shows("Işıl Şahin"));
    let with = l.stage.pixels();
    // The middle of the ring of the login on this screen.
    let place = hale_greeter::place::Place::login(1366.0, 768.0);
    let at = |x: f32, y: f32| with[y as usize * 1366 + x as usize];
    let (x, y) = (place.ring[0] + place.ring[2] / 2.0, place.ring[1] + place.ring[2] / 2.0);
    let before = without[y as usize * 1366 + x as usize];
    assert_ne!(at(x, y), before, "the picture is not there");
    assert!(l.stage.is_consistent());
}
