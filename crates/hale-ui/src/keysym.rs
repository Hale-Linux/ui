//! From key symbols, as xkb names them, to the keys the components know.

use crate::input::Code;
use xkbcommon::xkb::Keysym;

/// The key behind a symbol.
pub(crate) fn code(sym: Keysym) -> Code {
    match sym {
        Keysym::Return | Keysym::KP_Enter | Keysym::ISO_Enter => Code::Enter,
        Keysym::Escape => Code::Escape,
        Keysym::Tab | Keysym::ISO_Left_Tab | Keysym::KP_Tab => Code::Tab,
        Keysym::BackSpace => Code::Backspace,
        Keysym::Delete | Keysym::KP_Delete => Code::Delete,
        Keysym::Left | Keysym::KP_Left => Code::Left,
        Keysym::Right | Keysym::KP_Right => Code::Right,
        Keysym::Up | Keysym::KP_Up => Code::Up,
        Keysym::Down | Keysym::KP_Down => Code::Down,
        Keysym::Home | Keysym::KP_Home => Code::Home,
        Keysym::End | Keysym::KP_End => Code::End,
        Keysym::Page_Up | Keysym::KP_Page_Up => Code::PageUp,
        Keysym::Page_Down | Keysym::KP_Page_Down => Code::PageDown,
        Keysym::space | Keysym::KP_Space => Code::Space,
        s if (Keysym::F1.raw()..=Keysym::F35.raw()).contains(&s.raw()) => {
            Code::F((s.raw() - Keysym::F1.raw()) as u8 + 1)
        }
        s => s.key_char().filter(|c| !c.is_control()).map_or(Code::Other, Code::Char),
    }
}

/// What a key types: control characters are no text.
pub(crate) fn typed(text: Option<String>) -> Option<String> {
    text.filter(|t| !t.is_empty() && !t.chars().any(char::is_control))
}

/// The short name of a layout for the corner of a password field: `TR`, `TR F`.
pub(crate) fn short(layout: &str, variant: &str) -> String {
    let name = if variant.is_empty() { layout.to_owned() } else { format!("{layout} {variant}") };
    name.chars().filter(|c| c.is_alphanumeric() || *c == ' ').take(10).collect::<String>().to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_become_keys() {
        assert_eq!(code(Keysym::KP_Enter), Code::Enter);
        assert_eq!(code(Keysym::ISO_Left_Tab), Code::Tab);
        assert_eq!(code(Keysym::F12), Code::F(12));
        assert_eq!(code(Keysym::KP_7), Code::Char('7'));
        assert_eq!(code(Keysym::from_char('ğ')), Code::Char('ğ'));
        assert_eq!(code(Keysym::from_char('İ')), Code::Char('İ'));
        assert_eq!(code(Keysym::Shift_L), Code::Other);
        assert_eq!(code(Keysym::dead_acute), Code::Other);
    }

    #[test]
    fn only_text_is_text() {
        assert_eq!(typed(Some("ş".into())), Some("ş".into()));
        assert_eq!(typed(Some("\u{1b}".into())), None);
        assert_eq!(typed(Some(String::new())), None);
        assert_eq!((short("tr", "f").as_str(), short("tr", "").as_str()), ("TR F", "TR"));
    }
}
