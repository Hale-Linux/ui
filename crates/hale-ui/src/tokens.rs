//! Colours, sizes and times from the brand repository. Nothing here is typed by hand: `build.rs`
//! generates the constants from `tokens.json`.

/// A colour in sRGB with straight alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    /// Red.
    pub r: u8,
    /// Green.
    pub g: u8,
    /// Blue.
    pub b: u8,
    /// Opacity, 255 is solid.
    pub a: u8,
}

impl Color {
    /// Nothing at all.
    pub const CLEAR: Color = Color::rgba(0, 0, 0, 0);

    /// A colour from its four parts.
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// The same colour with its opacity multiplied by `by` (0 to 1).
    pub fn fade(self, by: f32) -> Self {
        Self { a: (f32::from(self.a) * by.clamp(0.0, 1.0)).round() as u8, ..self }
    }

    /// A colour between this one and `to`.
    pub fn mix(self, to: Color, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let m = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        Self { r: m(self.r, to.r), g: m(self.g, to.g), b: m(self.b, to.b), a: m(self.a, to.a) }
    }

    /// Relative luminance as defined by WCAG.
    pub fn luminance(self) -> f32 {
        let f = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }

    /// Contrast ratio against `other`, 1 to 21. Both have to be solid.
    pub fn contrast(self, other: Color) -> f32 {
        let (a, b) = (self.luminance() + 0.05, other.luminance() + 0.05);
        if a > b { a / b } else { b / a }
    }

    /// This colour laid over a solid `ground`.
    pub fn over(self, ground: Color) -> Color {
        Color { a: 255, ..ground.mix(Color { a: 255, ..self }, f32::from(self.a) / 255.0) }
    }
}

macro_rules! inks {
    ($($(#[$doc:meta])* $ink:ident $field:ident,)*) => {
        /// The colours of one mood.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct Palette { $($(#[$doc])* pub $field: Color,)* }

        impl Palette {
            /// Goes through all colours, each with the name of its field.
            pub(crate) fn each(&mut self, mut f: impl FnMut(&'static str, &mut Color)) {
                $(f(stringify!($field), &mut self.$field);)*
            }
        }

        /// The role a colour plays. Components name roles, the mood decides the colour.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Ink {
            $($(#[$doc])* $ink,)*
            /// Any other colour; for pictures and pointers only.
            Raw(Color),
        }

        impl Ink {
            /// The colour of this role in `palette`.
            pub fn of(self, palette: &Palette) -> Color {
                match self { $(Ink::$ink => palette.$field,)* Ink::Raw(c) => c }
            }
        }
    };
}

inks! {
    /// Behind everything.
    Sky sky,
    /// A quiet surface.
    Base base,
    /// A sheet standing on the line.
    Sheet sheet,
    /// A window or side panel.
    Panel panel,
    /// Raised above a panel.
    Raised raised,
    /// Under the pointer.
    Hover hover,
    /// Main text.
    Text text,
    /// Secondary text.
    Text2 text2,
    /// Quiet text, still readable.
    Text3 text3,
    /// The brand's bronze.
    Bronze bronze,
    /// Lines and marks that are active.
    Accent accent,
    /// Text that can be clicked.
    AccentText accent_text,
    /// Text on the accent colour.
    OnAccent on_accent,
    /// Behind the selected row.
    Selection selection,
    /// The ring.
    Ring ring,
    /// Something did not work.
    Red red,
    /// Something is done.
    Green green,
    /// Something needs care.
    Orange orange,
    /// Dividing lines.
    Hairline hairline,
    /// Edges of key caps and boxes.
    Border border,
    /// Under windows and sheets.
    Shadow shadow,
    /// The block of the main action.
    Action action,
    /// Text on that block.
    OnAction on_action,
}

/// Which set of colours is used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mood {
    /// Dark sky, ivory ring. The default.
    #[default]
    Night,
    /// Pale sky, bronze ring.
    Day,
    /// Solid bronze; only for the approval screen.
    Approval,
}

impl Mood {
    /// The colours of this mood.
    pub const fn palette(self) -> &'static Palette {
        match self {
            Mood::Night => &NIGHT,
            Mood::Day => &DAY,
            Mood::Approval => &APPROVAL,
        }
    }
}

include!(concat!(env!("OUT_DIR"), "/tokens.rs"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_readable_on_every_surface() {
        for (name, p) in [("night", &NIGHT), ("day", &DAY), ("approval", &APPROVAL)] {
            for (ground, g) in [("sky", p.sky), ("base", p.base), ("sheet", p.sheet), ("panel", p.panel)] {
                for (ink, c) in
                    [("text", p.text), ("text2", p.text2), ("text3", p.text3), ("accentText", p.accent_text)]
                {
                    let ratio = c.contrast(g);
                    assert!(ratio >= 4.5, "{name}: {ink} on {ground} is only {ratio:.2}");
                }
                let ratio = p.ring.contrast(g);
                assert!(ratio >= 3.0, "{name}: ring on {ground} is only {ratio:.2}");
            }
            assert!(p.on_action.contrast(p.action) >= 4.5, "{name}: text on the main action");
        }
    }

    #[test]
    fn colours_mix_and_cover() {
        let (a, b) = (Color::rgba(0, 0, 0, 255), Color::rgba(200, 100, 50, 255));
        assert_eq!(a.mix(b, 0.5), Color::rgba(100, 50, 25, 255));
        assert_eq!(b.fade(0.5).a, 128);
        assert_eq!(Color::rgba(255, 255, 255, 0).over(a), a);
    }
}
