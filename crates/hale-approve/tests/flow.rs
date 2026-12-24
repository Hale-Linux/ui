//! What a person does on the screen, and what of it reaches the system service.

mod common;

use common::*;
use hale_approve::{
    flow::{Msg, Page, Step},
    pam::Proof,
};
use hale_ui::{Code, Event, Key, Lang, Press};
use serde_json::{Value, json};

fn approved(id: &str, hash: &str, with: &str) -> Value {
    json!({"op": "approve", "id": id, "hash": hash, "with": with})
}

fn refused(id: &str) -> Value {
    json!({"op": "refuse", "id": id})
}

fn hold(s: &mut Screen, ms: f64) {
    s.stage.hold(Code::Enter);
    s.pass(ms);
    s.stage.release(Code::Enter);
}

#[test]
fn two_seconds_approve_exactly_what_was_shown() {
    let mut s = Screen::with(&[wifi()]);
    assert!(s.stage.shows("Wi-Fi güç tasarrufu kapatılacak") && s.stage.shows("wifi.powersave = 2"));
    s.stage.hold(Code::Enter);
    s.pass(1950.0);
    assert!(s.said().is_empty(), "the ring is not closed yet");
    s.pass(100.0);
    assert_eq!(s.said(), [approved("01WIFI", "h-wifi", "hold")]);
    s.pass(3000.0);
    assert!(s.said().is_empty(), "once is enough, however long the key stays down");
    s.stage.release(Code::Enter);
    s.result("01WIFI", true, "Onayladın, yapılıyor.", "");
    s.pending(&[]);
    assert!(s.stage.shows("Onayladın, yapılıyor"));
    s.pass(1700.0);
    assert_eq!(s.stage.ended(), Some(0));
    assert!(s.world.borrow().left);
}

#[test]
fn letting_go_changes_nothing() {
    let mut s = Screen::with(&[wifi()]);
    hold(&mut s, 1900.0);
    s.pass(1000.0);
    // Many short presses never add up.
    for _ in 0..40 {
        hold(&mut s, 150.0);
        s.pass(600.0);
    }
    assert!(s.said().is_empty());
    assert!(matches!(s.stage.app().page(), Page::Asking(_)));
}

#[test]
fn a_key_that_was_down_before_does_not_count() {
    let mut s = Screen::with(&[]);
    s.pending(&[wifi()]);
    for _ in 0..100 {
        s.stage.event(Event::Key(Key { press: Press::Repeat, ..Key::down(Code::Enter) }));
        s.pass(40.0);
    }
    assert!(s.said().is_empty());
}

#[test]
fn esc_refuses() {
    let mut s = Screen::with(&[wifi()]);
    s.stage.press(Code::Escape);
    assert_eq!(s.said(), [refused("01WIFI")]);
    s.result("01WIFI", true, "Tamam, hiçbir şey değişmedi.", "");
    assert!(s.stage.shows("Tamam, hiçbir şey değişmedi."));
    s.pass(1400.0);
    assert_eq!(s.stage.ended(), Some(0));
}

#[test]
fn keys_meant_for_the_desktop_do_nothing() {
    let mut s = Screen::new(Lang::Tr, 1366, 768, 1.0);
    s.pending(&[upgrade()]);
    s.pass(100.0);
    s.stage.write("merhaba");
    s.stage.press(Code::Escape);
    assert!(s.said().is_empty());
    match s.stage.app().page() {
        Page::Asking(a) => assert!(matches!(&a.step, Step::Password { typed, .. } if typed.is_empty())),
        other => panic!("{other:?}"),
    }
    s.pass(500.0);
    s.stage.press(Code::Escape);
    assert_eq!(s.said(), [refused("02UPGRADE")]);
}

#[test]
fn a_request_that_changes_needs_a_new_look_and_a_new_press() {
    let mut s = Screen::with(&[wifi()]);
    s.stage.hold(Code::Enter);
    s.pass(1900.0);
    s.pending(&[altered(&wifi(), "h-new")]);
    s.pass(3000.0);
    assert!(s.said().is_empty(), "the key was held for the old one");
    assert!(s.stage.shows("İstek az önce değişti. Yeniden oku.") && s.stage.shows("Başka bir şey yapılır."));
    s.stage.release(Code::Enter);
    hold(&mut s, 2100.0);
    assert_eq!(s.said(), [approved("01WIFI", "h-new", "hold")]);
}

#[test]
fn other_words_under_the_same_hash_are_a_change_too() {
    let mut s = Screen::with(&[wifi()]);
    s.stage.hold(Code::Enter);
    s.pass(1000.0);
    s.pending(&[altered(&wifi(), "h-wifi")]);
    match s.stage.app().page() {
        Page::Asking(a) => assert!(a.changed),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_expired_request_cannot_be_approved() {
    // It runs out while the key is held, between two looks at the clock.
    let mut s = Screen::with(&[wifi()]);
    s.world.borrow_mut().now = NOW + 180_000 - 2050;
    s.stage.hold(Code::Enter);
    s.pass(1990.0);
    s.world.borrow_mut().now += 100;
    s.stage.advance(20.0);
    assert!(s.said().is_empty());
    assert!(s.stage.shows("Bu isteğin süresi doldu") && s.stage.shows("Hiçbir şey değişmedi."));
    s.pass(1400.0);
    assert_eq!(s.stage.ended(), Some(0));

    // It ran out before the screen opened: it is not even shown.
    let mut old = wifi();
    old["expires"] = NOW.into();
    assert!(Screen::with(&[old]).stage.shows("Bekleyen bir onay yok"));
}

#[test]
fn a_withdrawn_request_goes_away() {
    let mut s = Screen::with(&[wifi()]);
    s.stage.hold(Code::Enter);
    s.pass(1500.0);
    s.pending(&[]);
    s.pass(1000.0);
    assert!(s.said().is_empty());
    assert!(s.stage.shows("Bu istek geri çekildi"));
}

#[test]
fn the_password_comes_before_the_key() {
    let mut s = Screen::with(&[upgrade()]);
    hold(&mut s, 2500.0);
    assert!(s.said().is_empty() && s.world.borrow().checks.is_empty(), "an empty password is not even checked");
    s.stage.write("yanlış");
    s.stage.press(Code::Enter);
    assert_eq!(s.world.borrow_mut().checks.pop(), Some((1000, "yanlış".into(), "h-upgrade".into())));
    s.stage.press(Code::Enter);
    assert!(s.world.borrow().checks.is_empty(), "one check at a time");
    s.checked("h-upgrade", Proof::Wrong);
    assert!(s.stage.shows("Parola yanlış. Yeniden yaz."));

    s.stage.write("Şifre 1");
    s.stage.hold(Code::Enter);
    assert_eq!(s.world.borrow_mut().checks.pop(), Some((1000, "Şifre 1".into(), "h-upgrade".into())));
    s.checked("h-other", Proof::Right);
    assert!(matches!(s.stage.app().page(), Page::Asking(a) if !a.proven), "that was another request");
    s.checked("h-upgrade", Proof::Right);
    s.pass(3000.0);
    assert!(s.said().is_empty(), "the Enter that sent the password is not the approval");
    s.stage.release(Code::Enter);
    hold(&mut s, 2100.0);
    assert_eq!(s.said(), [approved("02UPGRADE", "h-upgrade", "password")]);
}

#[test]
fn a_password_counts_for_one_request_only() {
    let mut s = Screen::with(&[upgrade()]);
    s.stage.write("doğru");
    s.stage.press(Code::Enter);
    s.checked("h-upgrade", Proof::Right);
    assert!(s.stage.shows("2 saniye basılı tut"));
    s.pending(&[altered(&upgrade(), "h-other")]);
    assert!(s.stage.shows("Bunun için parolan da gerekiyor."));
    s.pass(600.0);
    hold(&mut s, 2500.0);
    assert!(s.said().is_empty());
    // An answer about the old one that arrives late proves nothing either.
    s.stage.write("doğru");
    s.stage.press(Code::Enter);
    s.checked("h-upgrade", Proof::Right);
    s.pass(600.0);
    hold(&mut s, 2500.0);
    assert!(s.said().is_empty());
}

#[test]
fn five_wrong_passwords_close_the_screen() {
    let mut s = Screen::with(&[upgrade(), wifi()]);
    s.stage.press(Code::Escape);
    s.result("01WIFI", true, "", "");
    s.pass(1400.0);
    s.pass(600.0);
    s.said();
    for n in 1..=5 {
        s.stage.write("x");
        s.stage.press(Code::Enter);
        s.checked("h-upgrade", if n == 3 { Proof::Broken("test".into()) } else { Proof::Wrong });
        assert_eq!(s.stage.shows("Parola beş kez yanlış yazıldı"), n == 5);
    }
    s.pass(600.0);
    s.stage.press(Code::Enter);
    assert_eq!(s.stage.ended(), Some(0));
    assert!(s.said().is_empty());
}

#[test]
fn several_requests_come_one_after_another() {
    let mut s = Screen::with(&[script(), upgrade(), wifi()]);
    assert!(s.stage.shows("Wi-Fi güç tasarrufu kapatılacak") && s.stage.shows("1 / 3"), "the oldest first");
    hold(&mut s, 2100.0);
    s.result("01WIFI", true, "Onayladın, yapılıyor.", "");
    s.pending(&[upgrade(), script()]);
    s.pass(1700.0);
    assert!(s.stage.shows("Hale 45.2 sürümüne geçilecek") && s.stage.shows("2 / 3"));
    s.pass(600.0);
    s.stage.press(Code::Escape);
    s.result("02UPGRADE", true, "Tamam, hiçbir şey değişmedi.", "");
    s.pass(1400.0);
    assert!(s.stage.shows("Yönetici olarak bir komut çalıştırılacak") && s.stage.shows("3 / 3"));
    assert_eq!(s.said(), [approved("01WIFI", "h-wifi", "hold"), refused("02UPGRADE")]);
}

#[test]
fn a_long_request_has_to_be_read_first() {
    let mut s = Screen::with(&[script()]);
    assert!(s.stage.shows("Önce sonuna kadar oku"));
    hold(&mut s, 2500.0);
    assert!(s.said().is_empty());
    for _ in 0..3 {
        s.stage.press(Code::Down);
    }
    assert!(s.stage.shows("Önce sonuna kadar oku"));
    for _ in 0..20 {
        s.stage.press(Code::PageDown);
    }
    assert!(s.stage.shows("2 saniye basılı tut"));
    hold(&mut s, 2100.0);
    assert_eq!(s.said(), [approved("03SCRIPT", "h-script", "hold")]);

    // Another text under the same name has to be read again.
    let mut s = Screen::with(&[script()]);
    (0..20).for_each(|_| s.stage.press(Code::PageDown));
    let mut other = script();
    other["hash"] = "h-other".into();
    s.pending(&[other]);
    assert!(s.stage.shows("Önce sonuna kadar oku"));
}

#[test]
fn an_approval_that_did_not_count_says_so() {
    let mut s = Screen::with(&[wifi()]);
    hold(&mut s, 2100.0);
    s.said();
    s.pending(&[altered(&wifi(), "h-new")]);
    assert!(matches!(s.stage.app().page(), Page::Sent { .. }), "the answer comes first");
    s.result("01WIFI", false, "Bu sırada bilgisayarda bir şey değişti. Yeniden bak.", "");
    assert!(s.stage.shows("Onayın geçerli olmadı") && s.stage.shows("Bu sırada bilgisayarda bir şey değişti."));
    s.pass(600.0);
    s.stage.press(Code::Enter);
    assert!(s.stage.shows("Başka bir şey yapılır.") && s.stage.shows("2 saniye basılı tut"));
    s.stage.press(Code::Escape);
    assert!(s.said().is_empty(), "too early for the new page");
    s.pass(600.0);
    hold(&mut s, 2100.0);
    assert_eq!(s.said(), [approved("01WIFI", "h-new", "hold")]);
}

#[test]
fn nothing_waiting_is_said_and_then_the_desktop_returns() {
    let mut s = Screen::with(&[]);
    assert!(s.stage.shows("Bekleyen bir onay yok"));
    s.pass(2600.0);
    assert_eq!(s.stage.ended(), Some(0));

    // Something that arrives at the last moment is still shown.
    let mut s = Screen::with(&[]);
    s.pass(1000.0);
    s.pending(&[wifi()]);
    s.pass(5000.0);
    assert_eq!(s.stage.ended(), None);
    assert!(s.stage.shows("Wi-Fi güç tasarrufu kapatılacak"));
}

#[test]
fn without_the_system_service_nothing_can_be_approved() {
    let mut s = Screen::with(&[wifi()]);
    s.stage.hold(Code::Enter);
    s.pass(1000.0);
    s.send(Msg::Lost);
    s.pass(2000.0);
    assert!(s.said().is_empty());
    assert!(s.stage.shows("Sisteme ulaşılamıyor"));

    let mut s = Screen::new(Lang::En, 1366, 768, 1.0);
    s.pass(1000.0);
    assert!(s.stage.shows("Connecting to the system"));
    s.pass(8000.0);
    assert!(s.stage.shows("The system cannot be reached"));
    s.pass(12_100.0);
    assert_eq!(s.stage.ended(), Some(0));

    let mut s = Screen::with(&[wifi()]);
    s.world.borrow_mut().deaf = true;
    hold(&mut s, 2100.0);
    assert!(s.stage.shows("Sisteme ulaşılamıyor"));
}

#[test]
fn an_approval_without_an_answer_is_not_called_done() {
    let mut s = Screen::with(&[wifi()]);
    hold(&mut s, 2100.0);
    s.pass(20_100.0);
    assert!(s.stage.shows("Yanıt gelmedi") && s.stage.shows("Akış’ta görebilirsin."));
}

#[test]
fn without_a_keyboard_the_desktop_comes_back() {
    let mut s = Screen::with(&[wifi()]);
    s.stage.event(Event::Keyboard(false));
    assert!(s.stage.shows("Klavye bulunamadı"));
    s.pass(6000.0);
    s.stage.event(Event::Keyboard(true));
    assert!(s.stage.shows("Wi-Fi güç tasarrufu kapatılacak"));
    s.pass(20_000.0);
    assert_eq!(s.stage.ended(), None);
    s.stage.event(Event::Keyboard(false));
    s.pass(12_100.0);
    assert_eq!(s.stage.ended(), Some(0));
}

#[test]
fn it_says_every_second_that_it_works() {
    let mut s = Screen::with(&[wifi()]);
    let before = s.world.borrow().alive;
    s.pass(10_000.0);
    assert_eq!(s.world.borrow().alive - before, 10);
}

#[test]
fn hidden_letters_cannot_disguise_a_request() {
    let mut item = wifi();
    item["title"]["tr"] = "Zararsız \u{202e}lis\u{202c} şey".into();
    item["rows"][0]["code"] = "rm -rf /home\u{200b}\n\u{1b}[8m gizli".into();
    item["asked"]["who"] = "Me\u{200d}mo".into();
    let s = Screen::with(&[item]);
    assert!(s.stage.shows("Zararsız \u{fffd}lis\u{fffd} şey"));
    assert!(s.stage.shows("rm -rf /home\u{fffd}\n\u{fffd}[8m gizli"));
    assert!(s.stage.shows("Me\u{fffd}mo onayını istiyor."));
    assert!(!s.stage.shows("Memo’nun verdiği gerekçe"), "only the assistant itself is called Memo");
}

#[test]
fn a_name_counts_only_when_the_system_service_knows_it() {
    let s = Screen::with(&[wifi()]);
    assert!(s.stage.shows("Memo onayını istiyor.") && s.stage.shows("Memo’nun verdiği gerekçe: "));
    assert!(!s.stage.shows("tanınmayan program") && !s.stage.shows("yazmıştın"));

    let s = Screen::with(&[stranger(&wifi())]);
    assert!(!s.stage.shows("Memo onayını istiyor.") && !s.stage.shows("Memo’nun verdiği gerekçe"));
    assert!(s.stage.shows("Tanınmayan bir program onayını istiyor: Memo"));
    assert!(s.stage.shows("Memo (tanınmayan program)") && s.stage.shows("/home/deniz/.cache/güncelle/Memo"));
    assert!(s.stage.shows("Programın verdiği gerekçe: ") && s.stage.shows("hesap:\u{a0}deniz"));

    // A system service that does not say it at all, and one that has nothing to say.
    let mut old = wifi();
    old["asked"].as_object_mut().unwrap().remove("known");
    assert!(Screen::with(&[old.clone()]).stage.shows("Tanınmayan bir program onayını istiyor: Memo"));
    old["asked"] = Value::Null;
    let s = Screen::with(&[old]);
    assert!(s.stage.shows("Tanınmayan bir program onayını istiyor.") && !s.stage.shows("gerekçe"));

    // Another program that is known has its name, but not the voice of Memo.
    let mut other = wifi();
    other["asked"]["who"] = "Firefox".into();
    let s = Screen::with(&[other]);
    assert!(s.stage.shows("Firefox onayını istiyor.") && s.stage.shows("Programın verdiği gerekçe: "));
}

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

/// Whatever happens in whatever order: an approval only leaves for a request that is waiting at that
/// moment, has not expired, was on the screen for two seconds, and is proven where that is needed.
#[test]
fn no_order_of_events_gets_around_the_rules() {
    for seed in 1..=120u64 {
        let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut dice = move |n: u64| {
            r ^= r << 13;
            r ^= r >> 7;
            r ^= r << 17;
            r % n
        };
        let mut s = Screen::new(Lang::Tr, 480, 360, 1.0);
        s.pending(&[]);
        let mut waiting: Vec<Value> = Vec::new();
        let mut proven: Vec<String> = Vec::new();
        let mut versions = 0;
        let mut count = 0;
        while s.stage.ended().is_none() && count < 160 {
            count += 1;
            match dice(12) {
                0 | 1 => {
                    versions += 1;
                    let mut item = altered(&[wifi(), upgrade()][dice(2) as usize], &format!("v{versions}"));
                    item["expires"] = (s.world.borrow().now + 500 + dice(9000) as i64).into();
                    waiting.retain(|w| w["id"] != item["id"]);
                    waiting.push(item);
                    s.pending(&waiting);
                }
                2 if !waiting.is_empty() => {
                    waiting.remove(dice(waiting.len() as u64) as usize);
                    s.pending(&waiting);
                }
                3 | 4 => s.stage.hold(Code::Enter),
                5 => s.stage.release(Code::Enter),
                6 if dice(4) == 0 => s.stage.press(Code::Escape),
                7 => s.stage.write("a"),
                8 => {
                    let asked = s.world.borrow_mut().checks.pop();
                    if let Some((_, _, hash)) = asked {
                        let proof = if dice(2) == 0 { Proof::Wrong } else { Proof::Right };
                        if proof == Proof::Right {
                            proven.push(hash.clone());
                        }
                        s.checked(&hash, proof);
                    }
                }
                _ => s.pass(dice(2400) as f64),
            }
            for order in s.said() {
                let id = order["id"].as_str().unwrap().to_owned();
                if order["op"] == "approve" {
                    let item = waiting.iter().find(|w| w["id"] == order["id"]).expect("it was waiting");
                    assert_eq!(item["hash"], order["hash"], "seed {seed}");
                    assert_eq!(item["needs"], order["with"], "seed {seed}");
                    let hash = order["hash"].as_str().unwrap();
                    assert!(order["with"] == "hold" || proven.iter().any(|p| p == hash), "seed {seed}");
                }
                waiting.retain(|w| w["id"] != id.as_str());
                s.result(&id, true, "", "");
                s.pending(&waiting);
            }
            assert!(dice(16) != 0 || s.stage.is_consistent(), "seed {seed}");
        }
    }
}
