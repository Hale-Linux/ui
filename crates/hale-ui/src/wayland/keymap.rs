//! What the desktop's keymap says about its layouts.

use crate::keysym::short;

/// The short names of the layouts in a keymap, from the name of its symbols: `pc_tr(f)_us_2_inet(evdev)`.
pub(super) fn layouts(keymap: &str) -> Vec<String> {
    let name = keymap.split_once("xkb_symbols \"").and_then(|(_, rest)| rest.split_once('"')).map_or("", |n| n.0);
    let parts: Vec<&str> = name.split(['_', '+', ':']).collect();
    let mut found = Vec::new();
    for (i, part) in parts.iter().enumerate().skip(1) {
        // The first layout has no number, the others are followed by theirs.
        if i == 1 || parts.get(i + 1).is_some_and(|n| n.parse::<u8>().is_ok()) {
            let (layout, variant) = part.split_once('(').unwrap_or((part, ""));
            found.push(short(layout, variant.trim_end_matches(')')));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::layouts;

    #[test]
    fn layouts_are_found_in_a_keymap() {
        let map = |name: &str| format!("xkb_keymap {{\nxkb_symbols \"{name}\" {{\n");
        assert_eq!(layouts(&map("pc_tr_us_2_inet(evdev)")), ["TR", "US"]);
        assert_eq!(layouts(&map("pc+tr(f)+inet(evdev)")), ["TR F"]);
        assert_eq!(layouts(&map("pc_de_inet(evdev)_level3(ralt_switch)")), ["DE"]);
        assert!(layouts("nothing").is_empty());
    }
}
