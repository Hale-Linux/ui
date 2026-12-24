//! What the screen says when the session is locked, and when a program was in the way.

mod common;

use common::*;
use hale_approve::pam::Proof;
use hale_ui::{Code, Lang};
use serde_json::{Value, json};

#[test]
fn the_person_hears_which_program_was_in_the_way() {
    let mut s = Screen::with(&[wifi()]);
    assert!(!s.stage.shows("ekranı tutuyordu"));
    s.world.borrow_mut().ended = vec!["/home/deniz/\u{202e}tutan".into()];
    s.pass(1000.0);
    assert!(s.stage.shows("Bir program ekranı tutuyordu ve kapatıldı:"));
    assert!(s.stage.shows("/home/deniz/\u{fffd}tutan") && s.stage.shows("Wi-Fi güç tasarrufu kapatılacak"));
    s.locked(1000, 1);
    assert!(s.stage.shows("/home/deniz/\u{fffd}tutan"), "on every page");
}

fn revealed(uid: u32) -> Value {
    json!({"op": "reveal", "uid": uid})
}

#[test]
fn a_locked_session_shows_its_requests_after_the_password() {
    let mut s = Screen::new(Lang::Tr, 1366, 768, 1.0);
    s.locked(1000, 2);
    s.pass(600.0);
    assert!(s.stage.shows("2 istek bekliyor") && s.stage.shows("Ekran kilitli") && s.stage.shows("Hesap: deniz"));
    hold(&mut s, 2500.0);
    assert!(s.said().is_empty() && s.world.borrow().checks.is_empty(), "an empty password is not even checked");

    s.stage.write("yanlış");
    s.locked(1000, 3);
    assert!(s.stage.shows("3 istek bekliyor"));
    s.stage.press(Code::Enter);
    let (uid, typed, name) = s.world.borrow_mut().checks.pop().unwrap();
    assert_eq!((uid, typed.as_str()), (1000, "yanlış"), "one more request does not take away what is typed");
    s.checked(&name, Proof::Wrong);
    assert!(s.stage.shows("Parola yanlış. Yeniden yaz.") && s.said().is_empty());

    s.stage.write("doğru");
    s.stage.press(Code::Enter);
    let (_, _, name) = s.world.borrow_mut().checks.pop().unwrap();
    s.checked("h-wifi", Proof::Right);
    assert!(s.said().is_empty(), "that was asked for something else");
    s.checked(&name, Proof::Right);
    assert_eq!(s.said(), [revealed(1000)]);
    assert!(!s.stage.shows("istek bekliyor"));

    // From here on everything is as usual; the password was for looking, not for a request.
    s.pending(&[wifi(), upgrade()]);
    s.pass(600.0);
    assert!(s.stage.shows("Wi-Fi güç tasarrufu kapatılacak") && s.stage.shows("2 saniye basılı tut"));
    hold(&mut s, 2100.0);
    assert_eq!(s.said(), [approved("01WIFI", "h-wifi", "hold")]);
    s.result("01WIFI", true, "Onayladın, yapılıyor.", "");
    s.pending(&[upgrade()]);
    s.pass(1700.0);
    assert!(s.stage.shows("Bunun için parolan da gerekiyor."));
}

#[test]
fn nothing_can_be_approved_or_refused_behind_a_locked_session() {
    // The session is locked while a request is on the screen and the key is held.
    let mut s = Screen::with(&[wifi()]);
    s.stage.hold(Code::Enter);
    s.pass(1500.0);
    s.locked(1000, 1);
    s.pass(3000.0);
    s.stage.release(Code::Enter);
    assert!(s.said().is_empty());
    assert!(s.stage.shows("1 istek bekliyor") && !s.stage.shows("Wi-Fi"));
    s.stage.press(Code::Escape);
    assert!(s.said().is_empty(), "nobody has seen it, so nobody refuses it");
    assert_eq!(s.stage.ended(), Some(0));

    // The answer of the password check comes when the session of somebody else is locked.
    let mut s = Screen::with(&[]);
    s.locked(1000, 1);
    s.pass(600.0);
    s.stage.write("doğru");
    s.stage.press(Code::Enter);
    let (_, _, name) = s.world.borrow_mut().checks.pop().unwrap();
    s.locked(1001, 1);
    s.checked(&name, Proof::Right);
    assert!(s.said().is_empty());

    // Five wrong passwords close the screen here, too, and nothing of an earlier request stays in view.
    let mut s = Screen::with(&[wifi()]);
    s.locked(1000, 2);
    s.pass(600.0);
    for n in 1..=5 {
        s.stage.write("x");
        s.stage.press(Code::Enter);
        let (_, _, name) = s.world.borrow_mut().checks.pop().unwrap();
        s.checked(&name, Proof::Wrong);
        assert_eq!(s.stage.shows("Parola beş kez yanlış yazıldı"), n == 5);
    }
    assert!(!s.stage.shows("Wi-Fi") && s.said().is_empty());
    s.pass(12_100.0);
    assert_eq!(s.stage.ended(), Some(0));
}

#[test]
fn the_system_service_decides_how_long_a_session_is_locked() {
    // Unlocked by a login in the meantime: no password is needed any more.
    let mut s = Screen::with(&[]);
    s.locked(1000, 1);
    assert!(s.stage.shows("1 istek bekliyor"));
    s.pending(&[wifi()]);
    assert!(s.stage.shows("Wi-Fi güç tasarrufu kapatılacak"));

    // The last one is withdrawn.
    let mut s = Screen::with(&[]);
    s.locked(1000, 1);
    s.locked(1000, 0);
    assert!(s.stage.shows("Bekleyen bir onay yok"));

    // It does not answer after the password.
    let mut s = Screen::with(&[]);
    s.locked(1000, 1);
    s.pass(600.0);
    s.stage.write("doğru");
    s.stage.press(Code::Enter);
    let (_, _, name) = s.world.borrow_mut().checks.pop().unwrap();
    s.checked(&name, Proof::Right);
    s.pass(1000.0);
    assert!(s.stage.shows("Sisteme bağlanıyor"));
    s.pass(8100.0);
    assert!(s.stage.shows("Sisteme ulaşılamıyor"));
}
