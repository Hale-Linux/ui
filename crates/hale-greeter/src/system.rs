//! What the login screen asks this computer: the time, the battery, the keyboard, and to switch off.

use crate::people::{self, Memory, Person};
use hale_ui::{Mood, Portrait, Words, same, t};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// One file for each account with `night`, `day` or `auto`, for the screens before the desktop: they cannot
/// look into anybody's home. Without it the desktop is taken to be dark.
const MOODS: &str = "/var/lib/hale/mood";

/// What a file in [`MOODS`] means at this hour. `auto` changes at the hours of the theme, 7 and 19.
fn mood_of(told: &str, hour: u8) -> Mood {
    match told.trim() {
        "day" => Mood::Day,
        "auto" if (7..19).contains(&hour) => Mood::Day,
        _ => Mood::Night,
    }
}

/// A moment on the wall clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
    /// 0 to 60.
    pub second: u8,
    /// Day of the month.
    pub day: u8,
    /// 1 to 12.
    pub month: u8,
    /// 0 is Sunday.
    pub weekday: u8,
}

/// The battery of a portable computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    /// 0 to 100.
    pub percent: u8,
    /// The charger is plugged in.
    pub plugged: bool,
}

/// A keyboard layout as xkb knows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// `tr`
    pub layout: String,
    /// `f`, or empty.
    pub variant: String,
}

/// What the row of words at the lower edge can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    /// Sleep until a key is pressed.
    Sleep,
    /// Start again.
    Restart,
    /// Switch off.
    Off,
}

impl Power {
    fn verb(self) -> &'static str {
        match self {
            Power::Sleep => "suspend",
            Power::Restart => "reboot",
            Power::Off => "poweroff",
        }
    }
}

/// The world around the screen. Tests have one of their own.
pub trait Outside {
    /// Everybody who can log in.
    fn people(&self) -> Vec<Person>;
    /// The account that was used last.
    fn last(&self) -> Option<String>;
    /// Remembers the account that is used now.
    fn remember(&self, login: &str);
    /// Looks for the picture of an account. Takes a moment, so it runs in a thread.
    fn portrait(&self, login: &str) -> Box<dyn FnOnce() -> Option<Portrait> + Send>;
    /// How the desktop of this account will look when it opens.
    fn mood(&self, login: &str) -> Mood;
    /// The time.
    fn now(&self) -> Moment;
    /// The battery, if there is one.
    fn battery(&self) -> Option<Battery>;
    /// The keyboard layouts to choose from, the one in use first.
    fn layouts(&self) -> Vec<Layout>;
    /// Does what the word says; `Err` when it was refused. Takes a moment, so it runs in a thread.
    fn power(&self, what: Power) -> Box<dyn FnOnce() -> Result<(), String> + Send>;
}

/// This computer.
pub struct Computer {
    memory: Memory,
    layouts: Vec<Layout>,
}

impl Computer {
    /// With its own folder and the keyboard layouts to offer.
    pub fn new(folder: PathBuf, layouts: Vec<Layout>) -> Self {
        Self { memory: Memory::new(&folder), layouts }
    }
}

impl Outside for Computer {
    fn people(&self) -> Vec<Person> {
        people::all(&fs::read_to_string("/etc/passwd").unwrap_or_default())
    }

    fn last(&self) -> Option<String> {
        self.memory.read()
    }

    fn remember(&self, login: &str) {
        if let Err(e) = self.memory.write(login) {
            eprintln!("cannot remember who logged in: {e}");
        }
    }

    fn portrait(&self, login: &str) -> Box<dyn FnOnce() -> Option<Portrait> + Send> {
        let home = people::home(&fs::read_to_string("/etc/passwd").unwrap_or_default(), login);
        let places = pictures_of(login, home);
        Box::new(move || places.iter().find_map(|place| Portrait::read(place)))
    }

    fn mood(&self, login: &str) -> Mood {
        // `login` comes from /etc/passwd or was accepted by PAM, but it becomes part of a path here.
        if !people::is_login(login) {
            return Mood::Night;
        }
        let mut told = String::new();
        if let Ok(file) = fs::File::open(Path::new(MOODS).join(login)) {
            let _ = file.take(16).read_to_string(&mut told);
        }
        mood_of(&told, self.now().hour)
    }

    fn now(&self) -> Moment {
        // SAFETY: both functions only write to the values they are given.
        let tm = unsafe {
            let seconds = libc::time(std::ptr::null_mut());
            let mut tm = std::mem::zeroed::<libc::tm>();
            libc::localtime_r(&seconds, &mut tm);
            tm
        };
        let small = |n: i32| u8::try_from(n).unwrap_or_default();
        Moment {
            hour: small(tm.tm_hour),
            minute: small(tm.tm_min),
            second: small(tm.tm_sec),
            day: small(tm.tm_mday),
            month: small(tm.tm_mon + 1),
            weekday: small(tm.tm_wday),
        }
    }

    fn battery(&self) -> Option<Battery> {
        battery(Path::new("/sys/class/power_supply"))
    }

    fn layouts(&self) -> Vec<Layout> {
        self.layouts.clone()
    }

    fn power(&self, what: Power) -> Box<dyn FnOnce() -> Result<(), String> + Send> {
        Box::new(move || {
            let mut command = Command::new("/usr/bin/systemctl");
            command.args(["--no-ask-password", what.verb()]).stdin(Stdio::null());
            match command.output() {
                Ok(o) if o.status.success() => Ok(()),
                Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_owned()),
                Err(e) => Err(e.to_string()),
            }
        })
    }
}

/// Where the picture of an account may be, the best place first: the one the settings of the desktop
/// write to, then the person's own file, when it can be read from here.
fn pictures_of(login: &str, home: Option<PathBuf>) -> Vec<PathBuf> {
    let mut places = vec![Path::new("/var/lib/AccountsService/icons").join(login)];
    places.extend(home.map(|home| home.join(".face.icon")));
    places
}

/// All batteries that power the computer itself, taken together.
fn battery(folder: &Path) -> Option<Battery> {
    let (mut full, mut now, mut count, mut plugged) = (0, 0, 0, false);
    for entry in fs::read_dir(folder).ok()?.flatten() {
        let read = |name: &str| fs::read_to_string(entry.path().join(name)).ok().map(|s| s.trim().to_owned());
        match read("type").as_deref() {
            Some("Mains" | "USB") => plugged |= read("online").as_deref() == Some("1"),
            // Mice and headsets have a battery too, with the scope "Device".
            Some("Battery") if read("scope").as_deref() != Some("Device") => {
                if read("present").as_deref() == Some("0") {
                    continue;
                }
                let Some(percent) = read("capacity").and_then(|c| c.parse::<u32>().ok()) else { continue };
                let number = |names: [&str; 2]| names.iter().find_map(|n| read(n)?.parse::<u32>().ok());
                // Two batteries of different size: the larger one counts more.
                let size = number(["energy_full", "charge_full"]).unwrap_or(1).max(1) / 1000 + 1;
                full += size;
                now += size * percent.min(100);
                count += 1;
                plugged |= matches!(read("status").as_deref(), Some("Charging" | "Full" | "Not charging"));
            }
            _ => {}
        }
    }
    (count > 0).then(|| Battery { percent: (now / full).min(100) as u8, plugged })
}

impl Layout {
    /// A layout with its variant, which may be empty.
    pub fn new(layout: &str, variant: &str) -> Self {
        Self { layout: layout.to_owned(), variant: variant.to_owned() }
    }

    /// The name of the layout in words.
    pub fn name(&self) -> Words {
        match (self.layout.as_str(), self.variant.as_str()) {
            ("tr", "f") => t("Türkçe F", "Turkish F"),
            ("tr", "") => t("Türkçe Q", "Turkish Q"),
            ("us", "") => t("İngilizce (ABD)", "English (US)"),
            ("us", _) => t("İngilizce (ABD, özel)", "English (US, variant)"),
            ("gb", _) => t("İngilizce (Birleşik Krallık)", "English (UK)"),
            ("de", _) => t("Almanca", "German"),
            ("fr", _) => t("Fransızca", "French"),
            ("es", _) => t("İspanyolca", "Spanish"),
            ("it", _) => t("İtalyanca", "Italian"),
            ("az", _) => t("Azerbaycanca", "Azerbaijani"),
            ("ru", _) => t("Rusça", "Russian"),
            ("ara", _) => t("Arapça", "Arabic"),
            (other, _) => same(other.to_uppercase()),
        }
    }
}

/// The layouts to offer: what the installer chose (in `vconsole.conf` and the X11 configuration), then
/// the usual ones, so that nobody stands before a keyboard they cannot use.
pub fn layouts(vconsole: &str, x11: &str) -> Vec<Layout> {
    let mut all: Vec<Layout> = Vec::new();
    let mut add = |l: Layout| {
        if !l.layout.is_empty() && !all.contains(&l) {
            all.push(l);
        }
    };
    let console = |key: &str| {
        let lines = vconsole.lines().filter_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='));
        lines.map(|v| v.trim().trim_matches(['"', '\''])).rfind(|v| !v.is_empty())
    };
    let option = |key: &str| {
        let lines = x11.lines().filter(|l| !l.trim_start().starts_with('#') && l.contains("Option"));
        let mut values = lines.filter_map(|l| {
            let mut words = l.split('"').skip(1).step_by(2);
            (words.next()? == key).then(|| words.next())?
        });
        values.find(|v| !v.is_empty())
    };
    let mut several = |layouts: &str, variants: Option<&str>| {
        let mut variants = variants.unwrap_or_default().split(',');
        for layout in layouts.split(',') {
            add(Layout::new(plain(layout), plain(variants.next().unwrap_or_default())));
        }
    };
    if let Some(names) = option("XkbLayout") {
        several(names, option("XkbVariant"));
    } else if let Some(names) = console("XKBLAYOUT") {
        several(names, console("XKBVARIANT"));
    } else {
        match console("KEYMAP") {
            None => {}
            Some("trf" | "tr_f-latin5") => several("tr", Some("f")),
            Some(map) => several(map.split(['-', '_']).next().and_then(|m| m.get(..2)).unwrap_or_default(), None),
        }
    }
    add(Layout::new("tr", ""));
    add(Layout::new("tr", "f"));
    add(Layout::new("us", ""));
    all
}

/// Names of layouts are short and plain; anything else did not come from the installer.
fn plain(name: &str) -> &str {
    let name = name.trim();
    let fine = name.len() <= 32 && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    if fine { name } else { "" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mood_of_the_desktop() {
        for (told, hour, want) in [
            ("night\n", 12, Mood::Night),
            ("day\n", 23, Mood::Day),
            ("auto", 6, Mood::Night),
            ("auto", 7, Mood::Day),
            ("auto", 18, Mood::Day),
            ("auto", 19, Mood::Night),
            ("", 12, Mood::Night),
            ("../day", 12, Mood::Night),
        ] {
            assert_eq!(mood_of(told, hour), want, "{told} at {hour}");
        }
    }

    #[test]
    fn the_installed_layout_comes_first() {
        let is = |vconsole: &str, x11: &str, want: &[(&str, &str)]| {
            let want: Vec<_> = want.iter().map(|(l, v)| Layout::new(l, v)).collect();
            assert_eq!(layouts(vconsole, x11), want, "{vconsole}{x11}");
        };
        is("", "", &[("tr", ""), ("tr", "f"), ("us", "")]);
        is("KEYMAP=\"trf\"\n", "", &[("tr", "f"), ("tr", ""), ("us", "")]);
        is("KEYMAP=trq\nXKBLAYOUT=us\nXKBVARIANT=\n", "", &[("us", ""), ("tr", ""), ("tr", "f")]);
        is(
            "XKBLAYOUT=de,us\nXKBVARIANT=nodeadkeys,\n",
            "",
            &[("de", "nodeadkeys"), ("us", ""), ("tr", ""), ("tr", "f")],
        );
        let x11 = "Section \"InputClass\"\n  Identifier \"system-keyboard\"\n  MatchIsKeyboard \"on\"\n  \
            Option \"XkbLayout\" \"tr\"\n  Option \"XkbVariant\" \"f\"\nEndSection\n";
        is("KEYMAP=us\n", x11, &[("tr", "f"), ("tr", ""), ("us", "")]);
        is("XKBLAYOUT=$(rm -rf)\n", "", &[("tr", ""), ("tr", "f"), ("us", "")]);
    }

    #[test]
    fn batteries_are_added_up_and_mice_are_left_out() {
        let folder = std::env::temp_dir().join(format!("hale-greeter-power-{}", std::process::id()));
        let put = |device: &str, file: &str, value: &str| {
            fs::create_dir_all(folder.join(device)).unwrap();
            fs::write(folder.join(device).join(file), format!("{value}\n")).unwrap();
        };
        fs::create_dir_all(&folder).unwrap();
        assert_eq!(battery(&folder), None);
        put("mouse", "type", "Battery");
        put("mouse", "scope", "Device");
        put("mouse", "capacity", "5");
        assert_eq!(battery(&folder), None);
        put("BAT0", "type", "Battery");
        put("BAT0", "capacity", "80");
        put("BAT0", "energy_full", "30000000");
        put("BAT0", "status", "Discharging");
        put("AC", "type", "Mains");
        put("AC", "online", "0");
        assert_eq!(battery(&folder), Some(Battery { percent: 80, plugged: false }));
        put("BAT1", "type", "Battery");
        put("BAT1", "capacity", "20");
        put("BAT1", "energy_full", "30000000");
        put("BAT1", "status", "Discharging");
        put("AC", "online", "1");
        assert_eq!(battery(&folder), Some(Battery { percent: 50, plugged: true }));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_clock_tells_a_real_moment() {
        let now = Computer::new("/nonexistent".into(), Vec::new()).now();
        assert!(now.hour < 24 && now.minute < 60 && (1..=31).contains(&now.day));
        assert!((1..=12).contains(&now.month) && now.weekday < 7);
    }
}
