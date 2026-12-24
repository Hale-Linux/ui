//! Turkish and English side by side, and the way each writes numbers, sizes and times.

use serde::{Deserialize, Serialize};
use std::borrow::Cow;

mod tongue;

pub use tongue::Tongue;

/// The language on screen. It can change at any moment; nothing has to be rebuilt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Lang {
    /// Turkish.
    #[default]
    Tr,
    /// English.
    En,
}

impl Lang {
    /// Picks the language for a locale name such as `tr_TR.UTF-8`. `trv_TW` is not Turkish.
    pub fn from_locale(name: &str) -> Self {
        if name == "tr" || name.starts_with("tr_") { Lang::Tr } else { Lang::En }
    }

    /// Reads the language of the running program, then of the system. English when neither says.
    ///
    /// This is the rule of `internal/text` in `core`: a window, the service behind it and a terminal have to
    /// speak the same language.
    pub fn detect() -> Self {
        Self::said(|name| std::env::var(name).ok()).or_else(Self::of_settings).unwrap_or(Lang::En)
    }

    /// The language of the system first, then of the running program. For services that start with the
    /// computer: at its very first start they run before the language has been written down.
    pub fn of_system() -> Self {
        Self::of_settings().unwrap_or_else(Self::detect)
    }

    fn of_settings() -> Option<Self> {
        Self::in_settings(&std::fs::read_to_string("/etc/locale.conf").ok()?)
    }

    fn in_settings(text: &str) -> Option<Self> {
        Self::said(|name| {
            let value = text.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix('='))?;
            Some(value.trim_matches('"').to_owned())
        })
    }

    /// As gettext does it: `LANGUAGE` is a list, and it only counts beside a real locale. KDE's settings write
    /// the language somebody chose there and leave `LANG` as it was.
    fn said(value: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let set = |name| value(name).filter(|v| !v.is_empty());
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().find_map(set)?;
        if locale == "C" || locale == "POSIX" || locale.starts_with("C.") {
            return Some(Lang::En);
        }
        let first = set("LANGUAGE").unwrap_or(locale);
        Some(Self::from_locale(first.split(':').next().unwrap_or_default()))
    }

    /// The code used in contracts, `tr` or `en`.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Tr => "tr",
            Lang::En => "en",
        }
    }
}

/// The same text in both languages. The wire form is `{"tr": "…", "en": "…"}`; a missing one is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Words {
    /// Turkish.
    pub tr: Cow<'static, str>,
    /// English.
    pub en: Cow<'static, str>,
}

impl Words {
    /// The text in `lang`; when a service left that one empty, the other.
    pub fn get(&self, lang: Lang) -> &str {
        let (first, second) = match lang {
            Lang::Tr => (&self.tr, &self.en),
            Lang::En => (&self.en, &self.tr),
        };
        if first.is_empty() { second } else { first }
    }

    /// Whether there is nothing to show in either language.
    pub fn is_empty(&self) -> bool {
        self.tr.is_empty() && self.en.is_empty()
    }
}

/// Text in Turkish and English: `t("Kurulum", "Installation")`.
pub fn t(tr: impl Into<Cow<'static, str>>, en: impl Into<Cow<'static, str>>) -> Words {
    Words { tr: tr.into(), en: en.into() }
}

/// Text that is the same in both languages: a name, a path, a number.
pub fn same(text: impl Into<Cow<'static, str>>) -> Words {
    let text = text.into();
    Words { tr: text.clone(), en: text }
}

impl From<&'static str> for Words {
    fn from(s: &'static str) -> Self {
        same(s)
    }
}

impl From<String> for Words {
    fn from(s: String) -> Self {
        same(s)
    }
}

impl From<&Words> for Words {
    fn from(w: &Words) -> Self {
        w.clone()
    }
}

/// A number with one decimal where it helps: `1,4` in Turkish, `1.4` in English.
fn short(v: f64, lang: Lang) -> String {
    let s = if v >= 99.95 || (v - v.round()).abs() < 0.05 { format!("{v:.0}") } else { format!("{v:.1}") };
    if lang == Lang::Tr { s.replace('.', ",") } else { s }
}

/// A size in decimal units, as printed on disks: `512 GB`, `1,4 GB`.
pub fn bytes(n: u64) -> Words {
    let mut v = n as f64;
    let mut unit = "B";
    for next in ["kB", "MB", "GB", "TB", "PB"] {
        if v < 999.5 {
            break;
        }
        v /= 1000.0;
        unit = next;
    }
    let f = |lang| if unit == "B" { format!("{v:.0}\u{a0}B") } else { format!("{}\u{a0}{unit}", short(v, lang)) };
    t(f(Lang::Tr), f(Lang::En))
}

/// A speed: `24 MB/sn`, `24 MB/s`.
pub fn rate(bytes_per_second: u64) -> Words {
    let b = bytes(bytes_per_second);
    t(format!("{}/sn", b.tr), format!("{}/s", b.en))
}

/// A share of the whole: `%42`, `42%`.
pub fn percent(part: f32) -> Words {
    let n = (part.clamp(0.0, 1.0) * 100.0).floor() as u32;
    t(format!("%{n}"), format!("{n}%"))
}

/// How long something still takes, in the words people use.
pub fn remaining(seconds: u64) -> Words {
    match seconds {
        0..=9 => t("birkaç saniye kaldı", "a few seconds left"),
        10..=59 => {
            let s = seconds.div_ceil(10) * 10;
            t(format!("yaklaşık {s} saniye kaldı"), format!("about {s} seconds left"))
        }
        60..=89 => t("yaklaşık 1 dakika kaldı", "about a minute left"),
        90..=3599 => {
            let m = (seconds + 30) / 60;
            t(format!("yaklaşık {m} dakika kaldı"), format!("about {m} minutes left"))
        }
        _ => {
            let (h, m) = (seconds / 3600, seconds % 3600 / 60);
            let en = if h == 1 { "hour" } else { "hours" };
            t(format!("yaklaşık {h} saat {m} dakika kaldı"), format!("about {h} {en} {m} minutes left"))
        }
    }
}

/// The time of day, 24 hours.
pub fn clock(hour: u8, minute: u8) -> Words {
    same(format!("{hour:02}:{minute:02}"))
}

const MONTHS: [(&str, &str); 12] = [
    ("Ocak", "January"),
    ("Şubat", "February"),
    ("Mart", "March"),
    ("Nisan", "April"),
    ("Mayıs", "May"),
    ("Haziran", "June"),
    ("Temmuz", "July"),
    ("Ağustos", "August"),
    ("Eylül", "September"),
    ("Ekim", "October"),
    ("Kasım", "November"),
    ("Aralık", "December"),
];

const DAYS: [(&str, &str); 7] = [
    ("Pazar", "Sunday"),
    ("Pazartesi", "Monday"),
    ("Salı", "Tuesday"),
    ("Çarşamba", "Wednesday"),
    ("Perşembe", "Thursday"),
    ("Cuma", "Friday"),
    ("Cumartesi", "Saturday"),
];

/// A date: `24 Aralık Perşembe`, `Thursday 24 December`. `month` is 1 to 12, `weekday` 0 (Sunday) to 6.
pub fn date(day: u8, month: u8, weekday: u8) -> Words {
    let (m, d) = (MONTHS[usize::from(month.clamp(1, 12)) - 1], DAYS[usize::from(weekday % 7)]);
    t(format!("{day} {} {}", m.0, d.0), format!("{} {day} {}", d.1, m.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The table of `internal/text` in `core`: the services and the windows of Hale have to agree.
    #[test]
    fn a_window_speaks_the_language_of_the_desktop_around_it() {
        type Set<'a> = &'a [(&'a str, &'a str)];
        let cases: &[(&str, Set, Lang)] = &[
            ("nothing set", &[], Lang::En),
            ("turkish", &[("LANG", "tr_TR.UTF-8")], Lang::Tr),
            ("short form", &[("LANG", "tr")], Lang::Tr),
            ("another language that starts alike", &[("LANG", "trv_TW.UTF-8")], Lang::En),
            ("messages win over LANG", &[("LANG", "en_US.UTF-8"), ("LC_MESSAGES", "tr_TR.UTF-8")], Lang::Tr),
            ("LC_ALL wins", &[("LANG", "tr_TR.UTF-8"), ("LC_ALL", "de_DE.UTF-8")], Lang::En),
            ("LANGUAGE list", &[("LANG", "en_US.UTF-8"), ("LANGUAGE", "tr:en")], Lang::Tr),
            ("as KDE's settings change it", &[("LANG", "tr_TR.UTF-8"), ("LANGUAGE", "en_US:tr")], Lang::En),
            ("LANGUAGE without a locale", &[("LANGUAGE", "tr")], Lang::En),
            ("plain C with LANGUAGE", &[("LANG", "C.UTF-8"), ("LANGUAGE", "tr")], Lang::En),
            ("LC_ALL=C for the output of a program", &[("LANG", "tr_TR.UTF-8"), ("LC_ALL", "C")], Lang::En),
            ("empty is not set", &[("LANG", "tr_TR.UTF-8"), ("LC_ALL", ""), ("LANGUAGE", "")], Lang::Tr),
        ];
        let said = |set: Set| {
            Lang::said(|name| set.iter().find(|(n, _)| *n == name).map(|(_, v)| (*v).to_owned())).unwrap_or(Lang::En)
        };
        let wrong: Vec<&str> = cases.iter().filter(|(_, set, want)| said(set) != *want).map(|c| c.0).collect();
        assert!(wrong.is_empty(), "another language than the rest of Hale: {wrong:?}");
    }

    #[test]
    fn the_settings_of_the_system_name_the_language() {
        assert_eq!(Lang::in_settings("LC_TIME=de_DE.UTF-8\nLANG=\"tr_TR.UTF-8\"\n"), Some(Lang::Tr));
        assert_eq!(Lang::in_settings("LANG=en_US.UTF-8\n"), Some(Lang::En));
        assert_eq!(Lang::in_settings("LANG=en_US.UTF-8\nLANGUAGE=tr:en_US\n"), Some(Lang::Tr));
        assert_eq!(Lang::in_settings("LC_TIME=tr_TR.UTF-8\n"), None);
    }

    #[test]
    fn sizes_are_written_the_way_each_language_does() {
        assert_eq!(bytes(1_420_000_000), t("1,4\u{a0}GB", "1.4\u{a0}GB"));
        assert_eq!(bytes(512_110_190_592), same("512\u{a0}GB"));
        assert_eq!(bytes(999), same("999\u{a0}B"));
        assert_eq!(bytes(999_999_999), same("1\u{a0}GB"));
        assert_eq!(rate(24_000_000), t("24\u{a0}MB/sn", "24\u{a0}MB/s"));
        assert_eq!(percent(0.429), t("%42", "42%"));
        assert_eq!(percent(0.9999), t("%99", "99%"));
    }

    #[test]
    fn time_is_told_in_words() {
        assert_eq!(remaining(4).tr, "birkaç saniye kaldı");
        assert_eq!(remaining(31).en, "about 40 seconds left");
        assert_eq!(remaining(119).tr, "yaklaşık 2 dakika kaldı");
        assert_eq!(remaining(4000).en, "about 1 hour 6 minutes left");
        assert_eq!(date(24, 12, 4), t("24 Aralık Perşembe", "Thursday 24 December"));
    }

    #[test]
    fn a_missing_translation_falls_back() {
        assert_eq!(t("", "Only English").get(Lang::Tr), "Only English");
        assert_eq!(Lang::from_locale("tr_TR.UTF-8"), Lang::Tr);
        assert_eq!(Lang::from_locale("de_DE.UTF-8"), Lang::En);
    }

    #[test]
    fn the_wire_form_is_an_object() {
        let w: Words = serde_json::from_str(r#"{"tr":"Kapalı","en":"Off"}"#).unwrap();
        assert_eq!(w, t("Kapalı", "Off"));
    }
}
