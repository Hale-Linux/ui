//! Keeps words readable: colours that a person chose are moved as little as is needed.

use crate::tokens::{Color, Palette};

/// The least contrast of words, and of lines and marks, against what they stand on.
pub(super) const WORDS: f32 = 4.5;
pub(super) const MARKS: f32 = 3.0;

const WHITE: Color = Color::rgba(255, 255, 255, 255);
const BLACK: Color = Color::rgba(0, 0, 0, 255);

fn least(ink: Color, grounds: &[Color]) -> f32 {
    grounds.iter().map(|g| ink.contrast(*g)).fold(f32::INFINITY, f32::min)
}

/// White or black, whichever is easier to read on all of `grounds`.
fn pole(grounds: &[Color]) -> Color {
    if least(WHITE, grounds) >= least(BLACK, grounds) { WHITE } else { BLACK }
}

/// The colour nearest to `ink` that can be read on all of `grounds`.
fn fit(ink: Color, grounds: &[Color], wanted: f32) -> Color {
    if least(ink, grounds) >= wanted {
        return ink;
    }
    let end = pole(grounds);
    (1..=64).map(|i| ink.mix(end, i as f32 / 64.0)).find(|c| least(*c, grounds) >= wanted).unwrap_or(end)
}

/// `p` with every pair of words and ground in order. Grounds on which no colour at all can be read, some
/// nearly white and some nearly black, are replaced by the usual ones.
pub(super) fn readable(mut p: Palette, usual: &Palette) -> Palette {
    let all = |p: &Palette| [p.sky, p.base, p.sheet, p.panel, p.raised, p.hover];
    if least(pole(&all(&p)), &all(&p)) < WORDS {
        (p.sky, p.base, p.sheet) = (usual.sky, usual.base, usual.sheet);
        (p.panel, p.raised, p.hover) = (usual.panel, usual.raised, usual.hover);
    }
    let grounds = all(&p);
    let quiet = &grounds[..5];
    let end = pole(&grounds);
    // The chosen row lies over any of them, and has words on it too.
    let chosen = |c: Color| -> Vec<Color> { quiet.iter().map(|g| c.over(*g)).collect() };
    while p.selection.a > 0 && least(end, &chosen(p.selection)) < WORDS {
        p.selection.a = p.selection.a.saturating_sub(4);
    }
    let mut busy = chosen(p.selection);
    busy.extend(grounds);
    for ink in [&mut p.text, &mut p.text2] {
        *ink = fit(*ink, &busy, WORDS);
    }
    for ink in [&mut p.text3, &mut p.accent_text, &mut p.red, &mut p.green, &mut p.orange] {
        *ink = fit(*ink, quiet, WORDS);
    }
    for ink in [&mut p.accent, &mut p.ring] {
        *ink = fit(*ink, quiet, MARKS);
    }
    p.on_accent = fit(p.on_accent, &[p.accent], WORDS);
    // The main action takes on some of the accent under the pointer. Where that would be too much of a change
    // for its words, it becomes lighter or darker.
    let action = |to: Color, i: i32| p.action.mix(to, i as f32 / 16.0);
    let pressed = |c: Color| [c, c.mix(p.accent, 0.16), c.mix(p.accent, 0.35)];
    let away = if pole(&[p.action]) == BLACK { WHITE } else { BLACK };
    let fits = |c: &Color| least(pole(&pressed(*c)), &pressed(*c)) >= WORDS;
    let solid = (0..=16).map(|i| action(away, i)).find(fits).unwrap_or(away);
    p.on_action = fit(p.on_action, &pressed(solid), WORDS);
    p.action = solid;
    p
}
