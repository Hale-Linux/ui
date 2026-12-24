use super::{contrast::*, *};

fn read(text: &str) -> Design {
    Design::read(text).unwrap()
}

const VIOLET: &str = r##"{"version":1,"id":"1","moods":{
  "night":{"sky":"#242138","base":"#242138","sheet":"#2A2742","panel":"#2E2A48","raised":"#353152","hover":"#3E3960",
           "text":"#E6E1F7","text2":"#C9C2E6","text3":"#ABA3CF","accent":"#CBA6F7","accentText":"#CBA6F7",
           "ring":"#F5C2E7","selection":"#CBA6F742"},
  "day":{"accent":"#7A4FB0","accentText":"#7A4FB0","ring":"#7A4FB0"}},
  "fonts":{"heading":"Lora","text":"Inter","mono":"JetBrains Mono"},"scale":1.25,"radius":14,
  "motion":{"quick":60,"normal":110,"slow":210},"strip":{"height":46},"unknown":[1,2]}"##;

fn assert_readable(p: &Palette, why: &str) {
    let quiet = [p.sky, p.base, p.sheet, p.panel, p.raised];
    let chosen = quiet.map(|g| p.selection.over(g));
    let check = |name: &str, ink: Color, grounds: &[Color], least: f32| {
        assert_eq!(ink.a, 255, "{why}: {name} is solid");
        for g in grounds {
            assert!(ink.contrast(*g) >= least, "{why}: {name} {ink:?} on {g:?} is {:.2}", ink.contrast(*g));
        }
    };
    for (name, ink) in [("text", p.text), ("text2", p.text2)] {
        check(name, ink, &quiet, WORDS);
        check(name, ink, &chosen, WORDS);
        check(name, ink, &[p.hover], WORDS);
    }
    let words = [("text3", p.text3), ("accentText", p.accent_text), ("red", p.red), ("green", p.green)];
    words.iter().chain(&[("orange", p.orange)]).for_each(|(name, ink)| check(name, *ink, &quiet, WORDS));
    check("ring", p.ring, &quiet, MARKS);
    check("accent", p.accent, &quiet, MARKS);
    check("onAccent", p.on_accent, &[p.accent], WORDS);
    check("onAction", p.on_action, &[p.action, p.action.mix(p.accent, 0.16), p.action.mix(p.accent, 0.35)], WORDS);
}

#[test]
fn the_tokens_need_no_correction() {
    assert_eq!(read("{}"), Design::default());
    assert_readable(&NIGHT, "night");
    assert_readable(&DAY, "day");
}

#[test]
fn a_design_is_taken_as_it_is() {
    let d = read(VIOLET);
    assert_eq!(d.night.panel, Color::rgba(0x2E, 0x2A, 0x48, 255));
    assert_eq!(d.night.accent, Color::rgba(0xCB, 0xA6, 0xF7, 255));
    assert_eq!(d.night.selection, Color::rgba(0xCB, 0xA6, 0xF7, 0x42));
    assert_eq!(d.night.green, NIGHT.green, "what is not in the file is Hale's");
    assert_eq!(d.day.accent, Color::rgba(0x7A, 0x4F, 0xB0, 255));
    assert_eq!(d.families, [Some("Lora".into()), None, None], "its own fonts are inside the program");
    assert_eq!((d.scale, d.radius, d.motion), (1.25, 14.0, [60.0, 110.0, 210.0]));
    assert_readable(&d.night, "violet");
}

#[test]
fn what_is_broken_is_hales_own() {
    for text in ["", "{", "[]", "null", "7", "\"look\"", "{\"a\":1}}"] {
        assert!(Design::read(text).is_none(), "{text}");
    }
    let odd = r##"{"moods":{"night":{"sky":7,"base":"blue","sheet":"#12","panel":"#GGGGGG","raised":"#+12345",
        "text":null,"accent":{"r":1},"ring":"#ğğğ"},"day":[]},"fonts":{"text":"","heading":7,"mono":"a\u0007b"},
        "scale":"large","radius":null,"motion":[1,2]}"##;
    assert_eq!(read(odd), Design::default());
    let half = read(r##"{"moods":{"night":{"accent":"#CBA6F7","text":"purple"}},"radius":8,"scale":[]}"##);
    assert_eq!((half.night.accent, half.night.text), (Color::rgba(0xCB, 0xA6, 0xF7, 255), NIGHT.text));
    assert_eq!((half.radius, half.scale), (8.0, 1.0));
}

#[test]
fn numbers_are_brought_into_their_limits() {
    let d = read(r#"{"scale":40,"radius":-3,"motion":{"quick":-1,"normal":1e300,"slow":90000}}"#);
    assert_eq!((d.scale, d.radius, d.motion), (2.0, 0.0, [0.0, 1000.0, 1000.0]));
    let d = read(r#"{"scale":0.1,"radius":1e9}"#);
    assert_eq!((d.scale, d.radius), (0.8, 20.0));
}

#[test]
fn words_stay_readable_whatever_the_colours_are() {
    // Letters in the colour of the ground, grounds of both kinds, and letters one can look through.
    let same = r##"{"moods":{"night":{"text":"#1E2024","text2":"#25282D","text3":"#212328","accentText":"#000000",
        "accent":"#25282D","ring":"#25282D","onAccent":"#25282D","selection":"#FFFFFFFF","onAction":"#FFFFFF",
        "action":"#FFFFFF"},"day":{"sky":"#000000","sheet":"#FFFFFF","text":"#2A272300"}}}"##;
    let d = read(same);
    assert_readable(&d.night, "same");
    assert_readable(&d.day, "both kinds");
    assert_eq!((d.day.sky, d.day.sheet), (DAY.sky, DAY.sheet), "nothing can be read on black and white at once");

    // Any colours at all.
    let mut r = 0x9E37_79B9_7F4A_7C15u64;
    let mut dice = || {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        r
    };
    for round in 0..400 {
        let mut wild = NIGHT;
        let near = dice() as u32;
        wild.each(|name, ink| {
            let ground = ["sky", "base", "sheet", "panel", "raised", "hover"].contains(&name);
            // Every other time the grounds are alike, as in a design somebody would make.
            let n = if ground && round % 2 == 0 { near ^ (dice() as u32 & 0x0F0F_0F0F) } else { dice() as u32 };
            let [a, r, g, b] = n.to_be_bytes();
            *ink = Color::rgba(r, g, b, if ink.a == 255 { 255 } else { a });
        });
        assert_readable(&readable(wild, &NIGHT), &format!("round {round}: {wild:?}"));
    }
}

#[test]
fn times_follow_the_design() {
    let d = read(VIOLET);
    assert_eq!([120.0, 220.0, 420.0].map(|ms| d.time(ms)), [60.0, 110.0, 210.0]);
    assert_eq!(d.time(840.0), 420.0);
    assert!(!d.still());
    assert!(read(r#"{"motion":{"quick":0,"normal":0,"slow":0}}"#).still());
}

#[test]
fn a_page_grows_only_as_far_as_it_fits() {
    let d = read(r#"{"scale":2}"#);
    assert_eq!(d.zoom((2000.0, 2000.0), (600.0, 460.0)), 2.0);
    assert_eq!(d.zoom((900.0, 1000.0), (600.0, 460.0)), 1.5);
    assert_eq!(d.zoom((500.0, 300.0), (600.0, 460.0)), 1.0);
    assert_eq!(read(r#"{"scale":0.8}"#).zoom((500.0, 300.0), (600.0, 460.0)), 0.8);
}

#[test]
fn corners_are_as_round_as_there_is_room() {
    let d = read(r#"{"radius":14}"#);
    assert_eq!([400.0, 40.0, 20.0, 4.0].map(|side| d.round(RADIUS, side)), [14.0, 12.0, 6.0, 5.0]);
    assert_eq!(d.round(22.0, 44.0), 22.0, "a circle stays a circle");
    assert_eq!(read(r#"{"radius":0}"#).round(RADIUS, 40.0), 0.0);
}
