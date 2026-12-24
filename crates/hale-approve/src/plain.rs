//! Makes sure that nothing on the screen is hidden from the person who reads it.

/// What stands for a letter that cannot be seen or that changes the order of others.
const SIGN: char = '\u{fffd}';

fn is_hidden(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}' | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{2800}' | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}' | '\u{1d173}'..='\u{1d17a}'
            | '\u{e000}'..='\u{f8ff}' | '\u{e0000}'..='\u{10ffff}')
}

/// Text for one place: no line breaks, nothing hidden.
pub fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().map(|c| if is_hidden(c) { SIGN } else { c }).collect()
}

/// The name of an assistant: short, and without anything hidden. Empty when nothing is left.
pub fn name(text: &str) -> String {
    const LONGEST: usize = 32;
    let seen: String = text.chars().filter(|c| !is_hidden(*c) || c.is_whitespace()).take(4 * LONGEST).collect();
    let name = seen.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.chars().count() <= LONGEST {
        return name;
    }
    let short: String = name.chars().take(LONGEST - 1).collect();
    format!("{}…", short.trim_end())
}

/// A path, a setting or a command: line breaks stay, every space stays.
pub fn code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\n' => out.push('\n'),
            '\t' => out.push_str("    "),
            ' ' => out.push(' '),
            c if is_hidden(c) || c.is_whitespace() => out.push(SIGN),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_text_stays_as_it_is() {
        assert_eq!(words("  İğne,\n şu  çatıdan: ₺5 — “evet” 日本 "), "İğne, şu çatıdan: ₺5 — “evet” 日本");
        assert_eq!(code("a =\t1\n  b = ğ"), "a =    1\n  b = ğ");
    }

    #[test]
    fn a_name_is_short_and_plain() {
        assert_eq!(name(" Claude\u{202e}\u{1b}\n Code\0 "), "Claude Code");
        assert_eq!(name("\u{200b}\u{7}"), "");
        let long = name(&"ğ".repeat(5000));
        assert_eq!((long.chars().count(), long.ends_with('…')), (32, true));
    }

    #[test]
    fn hidden_letters_show_up() {
        // The right-to-left override makes "gpj.exe" look like "exe.jpg".
        for bad in ['\u{202e}', '\u{200b}', '\u{2066}', '\u{ad}', '\u{1b}', '\u{feff}', '\u{e0041}', '\0'] {
            assert_eq!(words(&format!("a{bad}b")), "a\u{fffd}b", "{bad:?}");
            assert_eq!(code(&format!("a{bad}b")), "a\u{fffd}b", "{bad:?}");
        }
        assert_eq!(code("a\r\nb\u{a0}c"), "a\u{fffd}\nb\u{fffd}c");
    }
}
