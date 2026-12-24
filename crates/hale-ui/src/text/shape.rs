//! Shaping and line breaking. Works in device pixels, so a screen at 1.5 is measured at the size it
//! is drawn and nothing shifts between layout and paint.

use super::fonts::{Face, Fonts};
use crate::{lang::Lang, tokens::Ink};
use std::{collections::HashMap, ops::Range, rc::Rc};
use swash::{
    shape::{Direction, ShapeContext},
    text::{Codepoint, Language, Script, analyze, cluster::Boundary},
};

/// Where the lines of a text start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextAlign {
    /// At the left edge.
    #[default]
    Start,
    /// In the middle.
    Center,
    /// At the right edge.
    End,
}

/// Everything that decides how a text is set; also the key under which the result is kept.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct TextKey {
    pub spans: Vec<(String, Face, Ink)>,
    /// Font size in 1/64 device pixels.
    pub size: u32,
    /// Line height in device pixels.
    pub line: u32,
    /// Letter spacing in 1/1000 em.
    pub tracking: i32,
    /// Widest line in device pixels, `u32::MAX` for no limit.
    pub width: u32,
    /// Lines beyond this are cut and end in "…".
    pub lines: u16,
    pub align: TextAlign,
    /// Every figure takes the same width.
    pub figures: bool,
    pub lang: Lang,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Glyph {
    pub font: u16,
    pub id: u16,
    pub x: f32,
    /// Baseline, from the top of the text.
    pub y: f32,
    pub ink: Ink,
}

/// A text that is ready to be drawn.
#[derive(Debug, Default)]
pub(crate) struct Shaped {
    pub glyphs: Vec<Glyph>,
    /// Font size in device pixels.
    pub size: f32,
    pub width: f32,
    pub height: f32,
    pub lines: u16,
    /// A line ends inside a word, because the word is wider than the room.
    pub broken: bool,
    /// Baseline of the first line.
    pub baseline: f32,
    /// Byte offset and x of every place a caret can stand (first line only).
    pub stops: Vec<(usize, f32)>,
    /// Names the content, for comparing two frames.
    pub id: u64,
}

impl Shaped {
    /// The x of the caret in front of `byte`.
    pub fn x_of(&self, byte: usize) -> f32 {
        self.stops.iter().rev().find(|s| s.0 <= byte).map_or(0.0, |s| s.1)
    }

    /// The caret position nearest to `x`.
    pub fn byte_at(&self, x: f32) -> usize {
        let near = |s: &&(usize, f32)| ((s.1 - x).abs() * 64.0) as i64;
        self.stops.iter().min_by_key(near).map_or(0, |s| s.0)
    }
}

struct Cluster {
    glyphs: Range<usize>,
    start: usize,
    advance: f32,
    space: bool,
    breaks: bool,
}

struct Kept {
    text: Rc<Shaped>,
    used: u64,
}

pub(crate) struct Shaper {
    context: ShapeContext,
    kept: HashMap<TextKey, Kept>,
    frame: u64,
    next: u64,
}

const SOFT_LIMIT: usize = 400;

impl Shaper {
    pub fn new() -> Self {
        Self { context: ShapeContext::with_max_entries(16), kept: HashMap::new(), frame: 0, next: 1 }
    }

    /// Forgets texts that have not been on screen for a while.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        if self.kept.len() > SOFT_LIMIT {
            let old = self.frame.saturating_sub(2);
            self.kept.retain(|_, k| k.used >= old);
        }
    }

    pub fn shape(&mut self, fonts: &mut Fonts, key: TextKey) -> Rc<Shaped> {
        if let Some(k) = self.kept.get_mut(&key) {
            k.used = self.frame;
            return k.text.clone();
        }
        let text = Rc::new(self.set(fonts, &key));
        self.kept.insert(key, Kept { text: text.clone(), used: self.frame });
        text
    }

    /// Like [`Shaper::shape`] but nothing is kept: for secrets.
    pub fn shape_once(&mut self, fonts: &mut Fonts, key: &TextKey) -> Rc<Shaped> {
        Rc::new(self.set(fonts, key))
    }

    fn set(&mut self, fonts: &mut Fonts, key: &TextKey) -> Shaped {
        self.next += 1;
        let size = key.size as f32 / 64.0;
        let line_height = key.line as f32;
        let (ascent, descent) = {
            let face = key.spans.first().map_or(Face::Text, |s| s.1);
            let font = fonts.first(face);
            let m = fonts.get(font).metrics(fonts.cut(font)).scale(size);
            (m.ascent, m.descent)
        };
        let first = ((line_height - ascent - descent) / 2.0 + ascent).round();
        let mut out = Shaped { size, id: self.next, baseline: first, ..Shaped::default() };
        let mut lines: Vec<(Range<usize>, f32)> = Vec::new();

        let mut offset = 0;
        let mut paragraph: Vec<(String, Face, Ink)> = Vec::new();
        for (text, face, ink) in &key.spans {
            for (i, part) in text.split('\n').enumerate() {
                if i > 0 {
                    self.paragraph(fonts, key, size, &paragraph, offset, &mut out, &mut lines);
                    offset += paragraph.iter().map(|p| p.0.len()).sum::<usize>() + 1;
                    paragraph.clear();
                }
                paragraph.push((visible(part), *face, *ink));
            }
        }
        self.paragraph(fonts, key, size, &paragraph, offset, &mut out, &mut lines);

        out.width = lines.iter().map(|l| l.1).fold(0.0, f32::max);
        let room = if key.width == u32::MAX { out.width } else { key.width as f32 };
        for (i, (range, width)) in lines.iter().enumerate() {
            let shift = match key.align {
                TextAlign::Start => 0.0,
                TextAlign::Center => ((room - width) / 2.0).max(0.0),
                TextAlign::End => (room - width).max(0.0),
            };
            for g in &mut out.glyphs[range.clone()] {
                g.x += shift;
                g.y += first + i as f32 * line_height;
            }
        }
        if key.align != TextAlign::Start && key.width != u32::MAX {
            out.width = out.width.max(room);
        }
        out.lines = lines.len() as u16;
        out.height = lines.len().max(1) as f32 * line_height;
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn paragraph(
        &mut self,
        fonts: &mut Fonts,
        key: &TextKey,
        size: f32,
        spans: &[(String, Face, Ink)],
        offset: usize,
        out: &mut Shaped,
        lines: &mut Vec<(Range<usize>, f32)>,
    ) {
        if lines.len() >= usize::from(key.lines) {
            return;
        }
        let mut glyphs = Vec::new();
        let clusters = self.clusters(fonts, key, size, spans, &mut glyphs);
        let limit = if key.width == u32::MAX { f32::INFINITY } else { key.width as f32 + 0.5 };
        if lines.is_empty() {
            let mut x = 0.0;
            for c in &clusters {
                out.stops.push((offset + c.start, x));
                x += c.advance;
            }
            out.stops.push((offset + spans.iter().map(|s| s.0.len()).sum::<usize>(), x));
        }

        let mut from = 0;
        while from < clusters.len() || from == 0 {
            let (mut to, mut x, mut end, mut fits) = (from, 0.0, from, true);
            while to < clusters.len() {
                let c = &clusters[to];
                if to > from && c.breaks {
                    end = to;
                }
                if !c.space && x + c.advance > limit && to > from {
                    fits = false;
                    break;
                }
                x += c.advance;
                to += 1;
            }
            let end = if fits {
                clusters.len()
            } else if end > from {
                end
            } else {
                to
            };
            let last = lines.len() + 1 == usize::from(key.lines) && end < clusters.len();
            out.broken |= !last && end < clusters.len() && !clusters[end].breaks;
            let mut visible = from..end;
            while visible.end > visible.start && clusters[visible.end - 1].space {
                visible.end -= 1;
            }
            if last {
                self.cut(fonts, key, size, spans, &clusters, &glyphs, from, limit, out, lines);
                return;
            }
            let begin = out.glyphs.len();
            let mut x = 0.0;
            for c in &clusters[visible] {
                out.glyphs.extend(glyphs[c.glyphs.clone()].iter().map(|g: &Glyph| Glyph { x: g.x + x, ..*g }));
                x += c.advance;
            }
            lines.push((begin..out.glyphs.len(), x));
            if end >= clusters.len() || lines.len() >= usize::from(key.lines) {
                return;
            }
            from = end;
        }
    }

    /// Puts as much of the rest as fits on the last line, followed by "…".
    #[allow(clippy::too_many_arguments)]
    fn cut(
        &mut self,
        fonts: &mut Fonts,
        key: &TextKey,
        size: f32,
        spans: &[(String, Face, Ink)],
        clusters: &[Cluster],
        glyphs: &[Glyph],
        from: usize,
        limit: f32,
        out: &mut Shaped,
        lines: &mut Vec<(Range<usize>, f32)>,
    ) {
        let (_, face, ink) = spans.last().cloned().unwrap_or_default_span();
        let mut dots = Vec::new();
        let end = self.clusters(fonts, key, size, &[("…".to_owned(), face, ink)], &mut dots);
        let tail: f32 = end.iter().map(|c| c.advance).sum();
        let begin = out.glyphs.len();
        let mut x = 0.0;
        for c in &clusters[from..] {
            if x + c.advance + tail > limit {
                break;
            }
            out.glyphs.extend(glyphs[c.glyphs.clone()].iter().map(|g| Glyph { x: g.x + x, ..*g }));
            x += c.advance;
        }
        out.glyphs.extend(dots.iter().map(|g| Glyph { x: g.x + x, ..*g }));
        lines.push((begin..out.glyphs.len(), x + tail));
    }

    fn clusters(
        &mut self,
        fonts: &mut Fonts,
        key: &TextKey,
        size: f32,
        spans: &[(String, Face, Ink)],
        glyphs: &mut Vec<Glyph>,
    ) -> Vec<Cluster> {
        let whole: String = spans.iter().map(|s| s.0.as_str()).collect();
        let breaks: Vec<usize> = whole
            .char_indices()
            .zip(analyze(whole.chars()))
            .filter(|(_, (_, b))| matches!(b, Boundary::Line | Boundary::Mandatory))
            .map(|((i, _), _)| i)
            .collect();
        let tracking = key.tracking as f32 / 1000.0 * size;
        let mut clusters = Vec::new();
        let mut base = 0;
        for (text, face, ink) in spans {
            for (range, font, script) in runs(fonts, text, *face) {
                let part = &text[range.clone()];
                let rtl = matches!(script, Script::Arabic | Script::Hebrew | Script::Syriac | Script::Thaana);
                let mut shaper = self
                    .context
                    .builder(fonts.get(font))
                    .script(script)
                    .language(Language::parse(key.lang.code()))
                    .direction(if rtl { Direction::RightToLeft } else { Direction::LeftToRight })
                    .size(size)
                    .normalized_coords(fonts.cut(font))
                    .features(&[("tnum", u16::from(key.figures)), ("liga", 0), ("clig", 0)])
                    .build();
                shaper.add_str(part);
                let begin = clusters.len();
                shaper.shape_with(|c| {
                    let first = glyphs.len();
                    let mut x = 0.0;
                    for g in c.glyphs {
                        glyphs.push(Glyph { font, id: g.id, x: x + g.x, y: -g.y, ink: *ink });
                        x += g.advance;
                    }
                    let start = base + range.start + c.source.start as usize;
                    clusters.push(Cluster {
                        glyphs: first..glyphs.len(),
                        start,
                        advance: x + tracking,
                        space: whole[start..].starts_with([' ', '\t']),
                        breaks: breaks.binary_search(&start).is_ok(),
                    });
                });
                if rtl && clusters[begin..].windows(2).all(|w| w[0].start < w[1].start) {
                    clusters[begin..].reverse();
                }
            }
            base += text.len();
        }
        clusters
    }
}

trait OrEmpty {
    fn unwrap_or_default_span(self) -> (String, Face, Ink);
}

impl OrEmpty for Option<(String, Face, Ink)> {
    fn unwrap_or_default_span(self) -> (String, Face, Ink) {
        self.unwrap_or((String::new(), Face::Text, Ink::Text))
    }
}

/// Splits a text wherever another font or script is needed.
fn runs(fonts: &mut Fonts, text: &str, face: Face) -> Vec<(Range<usize>, u16, Script)> {
    let mut all: Vec<(Range<usize>, u16, Script)> = Vec::new();
    for (i, c) in text.char_indices() {
        let end = i + c.len_utf8();
        let neutral = c.is_whitespace() || matches!(c.script(), Script::Common | Script::Inherited | Script::Unknown);
        if let Some(last) = all.last_mut() {
            let fits = c.is_whitespace() || fonts.get(last.1).charmap().map(c) != 0;
            let own = fonts.font_for(face, c);
            if fits
                && (own == last.1 || c.is_whitespace() || c.script() == Script::Inherited)
                && (neutral || c.script() == last.2)
            {
                last.0.end = end;
                continue;
            }
        }
        let script = if neutral { Script::Latin } else { c.script() };
        all.push((i..end, fonts.font_for(face, c), script));
    }
    all
}

/// Text can come from anywhere. Characters that steer the layout (direction overrides, control
/// characters) could make a screen say something it does not mean, so they are shown as "�".
fn visible(text: &str) -> String {
    let steers = |c: char| {
        c.is_control() && c != '\t'
            || matches!(c, '\u{61C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
    };
    if text.contains(steers) {
        text.chars().map(|c| if steers(c) { '\u{FFFD}' } else { c }).collect()
    } else {
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &str, width: u32) -> TextKey {
        TextKey {
            spans: vec![(text.to_owned(), Face::Text, Ink::Text)],
            size: 16 * 64,
            line: 23,
            tracking: 0,
            width,
            lines: u16::MAX,
            align: TextAlign::Start,
            figures: false,
            lang: Lang::Tr,
        }
    }

    #[test]
    fn lines_break_at_words_and_long_words_break_anywhere() {
        let (mut fonts, mut s) = (Fonts::new(), Shaper::new());
        let one = s.shape(&mut fonts, key("Bağlantı birkaç saniye kesilip geri gelir.", u32::MAX));
        assert_eq!(one.lines, 1);
        let two = s.shape(&mut fonts, key("Bağlantı birkaç saniye kesilip geri gelir.", 200));
        assert!(two.lines >= 2 && two.width <= 200.5, "{} lines, {} wide", two.lines, two.width);
        let path = s.shape(&mut fonts, key("/etc/NetworkManager/conf.d/90-wifi-guc.conf", 90));
        assert!(path.lines >= 3 && path.width <= 90.5);
        assert!(path.broken && !one.broken && !two.broken);
        let kept: usize = path.glyphs.len();
        assert_eq!(kept, "/etc/NetworkManager/conf.d/90-wifi-guc.conf".len(), "no letter is lost");
    }

    #[test]
    fn long_text_ends_in_dots() {
        let (mut fonts, mut s) = (Fonts::new(), Shaper::new());
        let mut k = key("Bağlantı birkaç saniye kesilip geri gelir, sonra yeniden kurulur.", 160);
        k.lines = 2;
        let text = s.shape(&mut fonts, k);
        assert_eq!(text.lines, 2);
        assert!(text.width <= 160.5);
    }

    #[test]
    fn new_lines_and_empty_text_have_a_height() {
        let (mut fonts, mut s) = (Fonts::new(), Shaper::new());
        assert_eq!(s.shape(&mut fonts, key("a\n\nb", 300)).lines, 3);
        assert_eq!(s.shape(&mut fonts, key("", 300)).height, 23.0);
    }

    #[test]
    fn carets_follow_letters() {
        let (mut fonts, mut s) = (Fonts::new(), Shaper::new());
        let text = s.shape(&mut fonts, key("ışık", u32::MAX));
        assert_eq!(text.stops.iter().map(|s| s.0).collect::<Vec<_>>(), [0, 2, 4, 6, 7]);
        assert_eq!(text.byte_at(text.x_of(4) + 0.4), 4);
        assert_eq!(text.byte_at(1000.0), 7);
    }

    #[test]
    fn text_cannot_steer_the_layout() {
        assert_eq!(visible("güvenli\u{202E}gnp.exe"), "güvenli\u{FFFD}gnp.exe");
        assert_eq!(visible("a\u{7}b\tc"), "a\u{FFFD}b\tc");
    }

    #[test]
    fn figures_are_equally_wide_where_that_is_wanted() {
        let (mut fonts, mut s) = (Fonts::new(), Shaper::new());
        let mut wide = |text, figures| s.shape(&mut fonts, TextKey { figures, ..key(text, u32::MAX) }).width;
        let (a, b) = (wide("1111", true), wide("8080", true));
        assert!((a - b).abs() < 0.01, "{a} and {b}");
        assert!(wide("1111", false) < a, "in a sentence a one is narrow");
    }
}
