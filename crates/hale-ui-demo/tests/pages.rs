//! Draws the pages in all colours, languages and sizes. With `HALE_UI_OUT` set, all pictures are written
//! there; some are compared with those in `tests/pictures`, see [`Stage::compare`].

use hale_ui::prelude::*;
use hale_ui_demo::{Gallery, PAGES};

#[test]
fn every_page_can_be_drawn() {
    let out = std::env::var("HALE_UI_OUT").ok();
    let kept = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pictures");
    let mut wrong = Vec::new();
    for page in 0..PAGES {
        for (w, h, scale) in [(1920, 1080, 1.0), (1366, 768, 1.0), (3840, 2160, 2.0)] {
            for (mood, lang) in [(Mood::Night, Lang::Tr), (Mood::Day, Lang::En), (Mood::Approval, Lang::Tr)] {
                if scale == 2.0 && mood != Mood::Night {
                    continue;
                }
                let options = Options { lang, mood, still: false };
                let mut stage = Stage::new(Gallery::new(page, false), w, h, scale, options);
                stage.advance(700.0);
                if let Some(dir) = &out {
                    stage.save(format!("{dir}/gallery/{}-{w}-{mood:?}-{}.png", page + 1, lang.code())).unwrap();
                }
                if w == 1366 && (mood == Mood::Night || page % 2 == 0) {
                    wrong.extend(stage.compare(format!("{kept}/{}-{mood:?}.png", page + 1)).err());
                }
                assert!(stage.is_consistent(), "partial drawing left something behind on page {page}");
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_page_can_be_used_without_a_mouse() {
    let mut stage = Stage::new(Gallery::new(0, false), 1366, 768, 1.0, Options::default());
    assert!(!stage.focused("name"), "a page without autofocus starts without focus");
    stage.press(Code::Tab);
    assert!(stage.focused("name"));
    stage.press_with(Code::Char('a'), Mods { ctrl: true, ..Mods::default() });
    stage.write("Şule Ünal");
    assert_eq!(stage.app().name(), "Şule Ünal");
    stage.press(Code::Enter);
    assert_eq!(stage.app().page, 1, "Enter presses the main action");
    stage.press(Code::F(4));
    assert!(stage.shows("Where should Hale go?"));
}

#[test]
fn the_ring_closes_only_when_the_key_is_held_to_the_end() {
    let mut stage = Stage::new(Gallery::new(4, false), 1366, 768, 1.0, Options::default());
    stage.hold(Code::Enter);
    for _ in 0..19 {
        stage.advance(100.0);
        assert!(stage.is_consistent(), "the closing ring left something behind");
    }
    stage.release(Code::Enter);
    stage.advance(1000.0);
    assert_eq!(stage.app().held(), 0);
    stage.hold(Code::Enter);
    stage.advance(2050.0);
    assert_eq!(stage.app().held(), 1);
    stage.advance(3000.0);
    assert_eq!(stage.app().held(), 1, "one hold counts once");
    stage.release(Code::Enter);
}

#[test]
fn nothing_is_drawn_while_nothing_happens() {
    for page in [0, 1, 4] {
        let mut stage = Stage::new(Gallery::new(page, false), 1366, 768, 1.0, Options::default());
        stage.advance(1000.0);
        stage.advance(5000.0);
        assert!(stage.engine().wake_at().is_infinite(), "page {page} keeps waking up");
        assert_eq!(stage.drawn, 0);
    }
}

#[test]
fn a_window_follows_the_design_of_a_person() {
    let look = r##"{"version":1,"moods":{"night":{"sky":"#242138","base":"#28243D","sheet":"#2C2843","panel":"#312C4A",
        "raised":"#3A3456","hover":"#443D64","text":"#E6E1F7","text2":"#C9C2E6","text3":"#ABA3CF","bronze":"#CBA6F7",
        "accent":"#CBA6F7","accentText":"#CBA6F7","onAccent":"#242138","selection":"#CBA6F742","ring":"#F5C2E7",
        "red":"#F2A0B5","green":"#A6E3B8","orange":"#F9D2A0","action":"#E6E1F7","onAction":"#242138"}},
        "scale":1.25,"radius":14}"##;
    let out = std::env::var("HALE_UI_OUT").ok();
    let kept = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/pictures");
    let mut wrong = Vec::new();
    for page in 0..PAGES {
        let mut stage = Stage::new(Gallery::new(page, false), 1366, 768, 1.0, Options::default());
        stage.follow(look, (800, 600));
        stage.advance(700.0);
        assert!(stage.is_consistent());
        if let Some(dir) = &out {
            stage.save(format!("{dir}/gallery/{}-design.png", page + 1)).unwrap();
        }
        if page == 0 {
            wrong.extend(stage.compare(format!("{kept}/{}-design.png", page + 1)).err());
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
