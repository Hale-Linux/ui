//! The design a person has given their desktop: `~/.config/hale/look.json`, written by `hale-design`.
//!
//! Only windows in the session of that person follow it ([`wayland`](crate::wayland) with
//! `Surface::Window`). The login screen, the approval screen, the password window and the installer always
//! look like Hale, so nothing that a program of the person can write may change them: they never get here.
//!
//! The file is not trusted. What is missing or makes no sense is taken from the tokens, one value at a
//! time, numbers are brought into their limits, and words stay readable whatever the colours are.

mod contrast;
mod faces;
mod watch;

pub(crate) use faces::find;
pub(crate) use watch::Watch;

use crate::{
    app::App,
    engine::Engine,
    parts::ROUNDED,
    text::Faces,
    tokens::{Color, DAY, MOTION_NORMAL, MOTION_QUICK, MOTION_SLOW, NIGHT, Palette, RADIUS},
};
use serde_json::Value;

/// What a design may say.
const SCALE: (f32, f32) = (0.8, 2.0);
const ROUND: (f32, f32) = (0.0, 20.0);
const SLOWEST: f32 = 1000.0;

/// Everything of a design that windows drawn by this toolkit follow.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Design {
    pub night: Palette,
    pub day: Palette,
    /// The families for headings, text and code. `None` is the one of Hale.
    pub families: [Option<String>; 3],
    /// What the page is enlarged by.
    pub scale: f32,
    pub radius: f32,
    /// How long a quick, a normal and a slow change take.
    pub motion: [f32; 3],
}

impl Default for Design {
    fn default() -> Self {
        Self {
            night: NIGHT,
            day: DAY,
            families: [None, None, None],
            scale: 1.0,
            radius: RADIUS,
            motion: [MOTION_QUICK, MOTION_NORMAL, MOTION_SLOW],
        }
    }
}

impl Design {
    /// Reads the text of a `look.json`. `None` when it is none at all.
    pub fn read(text: &str) -> Option<Self> {
        let all: Value = serde_json::from_str(text).ok().filter(Value::is_object)?;
        let usual = Self::default();
        let number = |v: &Value, (least, most): (f32, f32), usual: f32| {
            v.as_f64().map_or(usual, |n| (n as f32).clamp(least, most))
        };
        let time = |name: &str, usual: f32| number(&all["motion"][name], (0.0, SLOWEST), usual);
        let [quick, normal, slow] = usual.motion;
        Some(Self {
            night: palette(&all["moods"]["night"], usual.night),
            day: palette(&all["moods"]["day"], usual.day),
            families: [("heading", "Schibsted Grotesk"), ("text", "Inter"), ("mono", "JetBrains Mono")]
                .map(|(name, own)| family(&all["fonts"][name]).filter(|f| !f.eq_ignore_ascii_case(own))),
            scale: number(&all["scale"], SCALE, usual.scale),
            radius: number(&all["radius"], ROUND, usual.radius),
            motion: [time("quick", quick), time("normal", normal), time("slow", slow)],
        })
    }

    /// Nothing shall move.
    pub fn still(&self) -> bool {
        self.motion.iter().all(|ms| *ms <= 0.0)
    }

    /// How long a change takes that takes `ms` in Hale's own design.
    pub fn time(&self, ms: f32) -> f32 {
        let [quick, normal, slow] = self.motion;
        if ms <= MOTION_QUICK {
            ms * quick / MOTION_QUICK
        } else if ms < MOTION_SLOW {
            ms * normal / MOTION_NORMAL
        } else {
            ms * slow / MOTION_SLOW
        }
    }

    /// The radius of the corners of something whose shorter side is `side`. Only the radius of the
    /// tokens and that of buttons change, and a small box never becomes a circle: that would be the sign for one of several.
    pub fn round(&self, radius: f32, side: f32) -> f32 {
        let own = if radius == RADIUS {
            self.radius
        } else if radius == ROUNDED {
            self.radius * ROUNDED / RADIUS
        } else {
            return radius;
        };
        own.min((side * 0.3).max(RADIUS))
    }

    /// How much a page of `room` is enlarged. Not so much that less than `smallest` of it can be seen: the
    /// pages are made for that size, and a button nobody can reach would be worse than small letters.
    pub fn zoom(&self, room: (f32, f32), smallest: (f32, f32)) -> f32 {
        let most = (room.0 / smallest.0.max(1.0)).min(room.1 / smallest.1.max(1.0));
        self.scale.min(most.max(1.0))
    }
}

impl<A: App> Engine<A> {
    /// Gives the pages the design of the person, or with `None` the one of Hale.
    pub(crate) fn follow(&mut self, design: Option<Design>) {
        self.env.follow(design);
        self.redraw();
    }

    /// Sets the text in other fonts.
    pub(crate) fn set_faces(&mut self, faces: &Faces) {
        self.studio.set_faces(faces);
        self.redraw();
    }

    fn redraw(&mut self) {
        self.screens.iter_mut().for_each(|s| s.scene = Default::default());
        self.dirty = true;
    }
}

/// The name of a font family, when it can be one.
fn family(v: &Value) -> Option<String> {
    let name = v.as_str()?.trim();
    let fits = !name.is_empty() && name.chars().count() <= 100 && !name.contains(char::is_control);
    fits.then(|| name.to_owned())
}

/// `#RRGGBB` or `#RRGGBBAA`.
fn color(v: &Value) -> Option<Color> {
    let hex = v.as_str()?.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let n = u32::from_str_radix(hex, 16).ok()?;
    let [r, g, b, a] = match hex.len() {
        6 => (n << 8 | 0xFF).to_be_bytes(),
        8 => n.to_be_bytes(),
        _ => return None,
    };
    Some(Color::rgba(r, g, b, a))
}

fn palette(from: &Value, usual: Palette) -> Palette {
    let mut wanted = usual;
    wanted.each(|name, ink| {
        if let Some(c) = color(&from[camel(name)]) {
            // Letters and grounds are solid, whatever the file says: something else would shine through.
            *ink = if ink.a == 255 { Color { a: 255, ..c } } else { c };
        }
    });
    contrast::readable(wanted, &usual)
}

/// `accent_text` is called `accentText` in the file.
fn camel(name: &str) -> String {
    let mut up = false;
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c == '_' {
            up = true;
        } else {
            out.push(if up { c.to_ascii_uppercase() } else { c });
            up = false;
        }
    }
    out
}

#[cfg(test)]
mod tests;
