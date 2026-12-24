//! Whether the desktop is in its night or its day colours right now, as KDE's settings say it.

use hale_ui::Mood;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The mood of the desktop. Without any colours it is night.
pub fn detect() -> Mood {
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let config = set("XDG_CONFIG_HOME").unwrap_or_else(|| format!("{}/.config", set("HOME").unwrap_or_default()));
    let config = Path::new(&config);
    let mut folders = vec![config.to_owned(), config.join("kdedefaults")];
    folders.extend(set("XDG_CONFIG_DIRS").unwrap_or_default().split(':').map(PathBuf::from));
    folders.extend(["/etc/hale/xdg", "/usr/share/hale/xdg", "/etc/xdg"].map(PathBuf::from));
    let files =
        folders.iter().filter(|f| f.is_absolute()).filter_map(|f| fs::read_to_string(f.join("kdeglobals")).ok());
    files.into_iter().find_map(|f| background(&f)).map_or(Mood::Night, of)
}

/// The same limit as in KDE's portal and in hale-mood, so that everything changes together.
fn of([r, g, b]: [u32; 3]) -> Mood {
    if (r * 11 + g * 16 + b * 5) / 32 >= 192 { Mood::Day } else { Mood::Night }
}

/// `BackgroundNormal` of the group `Colors:Window`, as `r,g,b` or `#rrggbb`.
fn background(file: &str) -> Option<[u32; 3]> {
    let mut lines = file.lines().map(str::trim).skip_while(|l| *l != "[Colors:Window]").skip(1);
    let value = lines.by_ref().take_while(|l| !l.starts_with('[')).find_map(|l| {
        let (key, value) = l.split_once('=')?;
        (key.split('[').next()?.trim() == "BackgroundNormal").then(|| value.trim())
    })?;
    if let Some(hex) = value.strip_prefix('#').filter(|h| h.len() == 6) {
        let all = u32::from_str_radix(hex, 16).ok()?;
        return Some([all >> 16, all >> 8 & 255, all & 255]);
    }
    let mut parts = value.split(',').map(|p| p.trim().parse::<u32>().ok().filter(|p| *p < 256));
    Some([parts.next()??, parts.next()??, parts.next()??])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_colours_say_whether_it_is_day() {
        let is = |file: &str, want: Option<Mood>| assert_eq!(background(file).map(of), want, "{file}");
        is("[Colors:View]\nBackgroundNormal=1,1,1\n[Colors:Window]\nBackgroundNormal=243,241,236\n", Some(Mood::Day));
        is("[Colors:Window]\nForegroundNormal=1,1,1\nBackgroundNormal=#16181d\n", Some(Mood::Night));
        is("[Colors:Window]\nBackgroundNormal=300,1,1\n", None);
        is("[Colors:Window]\n[General]\nBackgroundNormal=1,1,1\n", None);
        is("", None);
    }
}
