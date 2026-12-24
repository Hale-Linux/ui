//! Turns `tokens.json` (a copy of the one in the brand repository) into Rust constants.

use serde_json::Value;
use std::fmt::Write as _;
use std::{env, fs, path::Path};

const INKS: [&str; 23] = [
    "sky",
    "base",
    "sheet",
    "panel",
    "raised",
    "hover",
    "text",
    "text2",
    "text3",
    "bronze",
    "accent",
    "accentText",
    "onAccent",
    "selection",
    "ring",
    "red",
    "green",
    "orange",
    "hairline",
    "border",
    "shadow",
    "action",
    "onAction",
];

fn color(v: &Value, at: &str) -> String {
    let s = v.as_str().unwrap_or_else(|| panic!("{at} is not a colour"));
    let hex = s.strip_prefix('#').unwrap_or_else(|| panic!("{at}: {s} has no #"));
    let full = match hex.len() {
        6 => format!("{hex}FF"),
        8 => hex.to_owned(),
        _ => panic!("{at}: {s} is not #RRGGBB or #RRGGBBAA"),
    };
    let n = u32::from_str_radix(&full, 16).unwrap_or_else(|_| panic!("{at}: {s} is not hexadecimal"));
    let [r, g, b, a] = n.to_be_bytes();
    format!("Color::rgba({r}, {g}, {b}, {a})")
}

fn number(v: &Value, at: &str) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("{at} is not a number"))
}

fn list(v: &Value, at: &str) -> String {
    let all = v.as_array().unwrap_or_else(|| panic!("{at} is not a list"));
    let parts: Vec<String> = all.iter().map(|n| format!("{:?}", number(n, at))).collect();
    format!("[f32; {}] = [{}]", parts.len(), parts.join(", "))
}

fn snake(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_uppercase() {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

fn main() {
    println!("cargo:rerun-if-changed=tokens.json");
    let json: Value = serde_json::from_str(&fs::read_to_string("tokens.json").unwrap()).expect("tokens.json is valid");
    let mut out = String::new();

    for mood in ["night", "day", "approval"] {
        writeln!(out, "/// The {mood} colours.\npub const {}: Palette = Palette {{", mood.to_uppercase()).unwrap();
        for ink in INKS {
            let at = format!("moods.{mood}.{ink}");
            writeln!(out, "    {}: {},", snake(ink), color(&json["moods"][mood][ink], &at)).unwrap();
        }
        out.push_str("};\n");
    }

    let t = &json["type"];
    writeln!(out, "/// Sizes of running text.\npub const TEXT_SIZES: {};", list(&t["text"], "type.text")).unwrap();
    writeln!(out, "/// Sizes of headings.\npub const HEADING_SIZES: {};", list(&t["heading"], "type.heading")).unwrap();
    writeln!(out, "/// Steps for gaps and margins.\npub const SPACE: {};", list(&json["space"], "space")).unwrap();

    let mut constant = |doc: &str, name: &str, v: &Value| {
        writeln!(out, "/// {doc}\npub const {name}: f32 = {:?};", number(v, name)).unwrap();
    };
    constant("Line height of running text.", "TEXT_LINE", &t["lineHeight"]["text"]);
    constant("Line height of headings.", "HEADING_LINE", &t["lineHeight"]["heading"]);
    constant("Letter spacing of headings, in em.", "HEADING_TRACKING", &t["headingTracking"]);
    constant("The one corner radius.", "RADIUS", &json["radius"]);
    constant("A line at rest.", "LINE_REST", &json["line"]["rest"]);
    constant("A line that has the focus.", "LINE_FOCUS", &json["line"]["focus"]);
    constant("A dividing line.", "LINE_HAIRLINE", &json["line"]["hairline"]);
    for (key, doc) in [
        ("openAt", "Where the waiting ring opens, in degrees (0 is right, clockwise)."),
        ("openGap", "How wide it opens, in degrees."),
        ("workingArc", "Length of the heavy part, in degrees."),
        ("workingWeight", "Weight of the heavy part, in strokes."),
        ("smallStroke", "Stroke of the small ring."),
        ("smallSize", "Diameter of the small ring."),
        ("turnSeconds", "One turn of the heavy part."),
        ("brokenAngle", "Angle of the cut through the broken ring."),
        ("brokenSlip", "How far the halves slip along the cut, in diameters."),
        ("brokenApart", "How far the halves move apart, in diameters."),
    ] {
        constant(doc, &format!("RING_{}", snake(key).to_uppercase()), &json["ring"][key]);
    }
    for (key, doc) in [
        ("quick", "A small change, in milliseconds."),
        ("normal", "A sheet rising, in milliseconds."),
        ("slow", "A page changing, in milliseconds."),
        ("holdToApprove", "How long a key is held to approve, in milliseconds."),
    ] {
        constant(doc, &format!("MOTION_{}", snake(key).to_uppercase()), &json["motion"][key]);
    }

    for (key, doc) in [
        ("haze", "The night sky itself."),
        ("warmEdge", "The inner edge of the ring in the night sky."),
        ("crest", "The bright line of that ring."),
        ("coolGlow", "The light around it."),
    ] {
        let value = color(&json["sky"]["night"][key], &format!("sky.night.{key}"));
        writeln!(out, "/// {doc}\npub const SKY_{}: Color = {value};", snake(key).to_uppercase()).unwrap();
    }
    for (key, doc) in [
        ("top", "The day sky at its upper edge."),
        ("middle", "The day sky in the middle."),
        ("bottom", "The day sky at the horizon."),
        ("light", "The light around the ring by day."),
        ("warm", "The warmest light, close to the ring by day."),
    ] {
        let value = color(&json["sky"]["day"][key], &format!("sky.day.{key}"));
        writeln!(out, "/// {doc}\npub const SKY_{}: Color = {value};", key.to_uppercase()).unwrap();
    }

    let dir = env::var("OUT_DIR").unwrap();
    fs::write(Path::new(&dir).join("tokens.rs"), out).unwrap();
}
