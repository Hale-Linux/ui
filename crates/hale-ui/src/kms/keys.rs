//! Keyboards: from the kernel's key numbers to text, with the layout a person chose.

use super::{
    access::Access,
    evdev::{Device, Input, KeySet, key, led},
};
use crate::{
    input::{Event, Key, Mods, Press},
    keysym::{code, short, typed},
};
use std::{ffi::OsStr, path::Path};
use xkbcommon::xkb::{self, KeyDirection, Keycode, Keymap, Keysym, State, compose};

struct Board {
    device: Device,
    down: KeySet,
    /// The lamps as the desktop left them; they get their old state back.
    lamps: u8,
    grabbed: bool,
}

/// All keyboards together: a letter on one and shift on another work as one would expect.
pub(super) struct Keyboards {
    access: Access,
    context: xkb::Context,
    state: State,
    names: Vec<String>,
    group: u32,
    compose: Option<compose::State>,
    no_compose: bool,
    boards: Vec<Board>,
    /// Keys that were held when the keyboards were opened: they count only after they came up once.
    stale: KeySet,
    /// The lamps that have told already whether their lock is on.
    told: u8,
    pub physical_only: bool,
    pub grab: bool,
    /// The number pad writes digits, whatever Num Lock says.
    pub digits: bool,
}

/// Something a key asks of the back end itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Wish {
    /// Ctrl+Alt+F1 and its neighbours.
    Terminal(u16),
}

fn keymap(context: &xkb::Context, layout: &str, variant: &str) -> Option<Keymap> {
    // Names come from configuration files and end up in paths.
    let sane = |s: &str| s.len() < 128 && s.chars().all(|c| c.is_ascii_alphanumeric() || "_,-()".contains(c));
    if !sane(layout) || !sane(variant) {
        return None;
    }
    let options = if layout.contains(',') { "grp:win_space_toggle" } else { "" };
    let options = Some(options.to_owned());
    Keymap::new_from_names(context, "evdev", "pc105", layout, variant, options, xkb::KEYMAP_COMPILE_NO_FLAGS)
}

fn names(layout: &str, variant: &str) -> Vec<String> {
    let mut variants = variant.split(',');
    layout.split(',').map(|l| short(l, variants.next().unwrap_or_default())).collect()
}

impl Keyboards {
    /// Without any device yet. An unknown layout becomes the American one.
    pub fn new(access: Access, layout: &str, variant: &str) -> Option<Self> {
        let mut context = xkb::Context::new(xkb::CONTEXT_NO_ENVIRONMENT_NAMES);
        context.set_log_level(xkb::LogLevel::Critical);
        let (map, names) = match keymap(&context, layout, variant) {
            Some(map) => (map, names(layout, variant)),
            None => (keymap(&context, "us", "")?, names("us", "")),
        };
        Some(Self {
            state: State::new(&map),
            context,
            names,
            group: 0,
            compose: None,
            no_compose: false,
            boards: Vec::new(),
            access,
            stale: KeySet::default(),
            told: 0,
            physical_only: false,
            grab: false,
            digits: false,
        })
    }

    /// Changes the layout; caps and num lock stay as they are. False when xkb does not know it.
    pub fn set_layout(&mut self, layout: &str, variant: &str, out: &mut Vec<Event>) -> bool {
        let Some(map) = keymap(&self.context, layout, variant) else { return false };
        let (caps, num) = (self.lit(xkb::LED_NAME_CAPS), self.lit(xkb::LED_NAME_NUM));
        self.state = State::new(&map);
        self.names = names(layout, variant);
        self.group = 0;
        self.lock(caps, num);
        out.push(self.layout());
        true
    }

    /// The name of the layout in use.
    pub fn layout(&self) -> Event {
        Event::Layout(self.names.get(self.group as usize).cloned().unwrap_or_default())
    }

    fn lit(&self, name: &str) -> bool {
        self.state.led_name_is_active(name)
    }

    /// The locks that are on, as lamps.
    fn locks(&self) -> u8 {
        (if self.lit(xkb::LED_NAME_CAPS) { led::CAPS } else { 0 })
            | (if self.lit(xkb::LED_NAME_NUM) { led::NUM } else { 0 })
    }

    /// Believes the lamps `which` of a keyboard. True when that changed something.
    fn believe(&mut self, lamps: u8, which: u8) -> bool {
        let (before, wanted) = (self.locks(), (self.locks() & !which) | (lamps & which));
        self.lock(wanted & led::CAPS != 0, wanted & led::NUM != 0);
        before != self.locks()
    }

    fn lock(&mut self, caps: bool, num: bool) {
        for (wanted, name, code) in
            [(caps, xkb::LED_NAME_CAPS, key::CAPS_LOCK), (num, xkb::LED_NAME_NUM, key::NUM_LOCK)]
        {
            if self.lit(name) != wanted {
                self.state.update_key(keycode(code), KeyDirection::Down);
                self.state.update_key(keycode(code), KeyDirection::Up);
            }
        }
    }

    /// Opens a keyboard. False when the device is something else, or not allowed here.
    pub fn add(&mut self, path: &Path, out: &mut Vec<Event>) -> bool {
        if self.boards.iter().any(|b| b.device.path() == path) {
            return true;
        }
        let Ok(device) = Device::through(&self.access, path) else { return false };
        if !device.is_keyboard() {
            return false;
        }
        if let Some(why) = self.physical_only.then(|| device.doubt()).flatten() {
            eprintln!("keyboard: {} does not count: {why}", path.display());
            return false;
        }
        let grabbed = self.grab && device.grab(true).is_ok();
        if self.grab && !grabbed {
            // Somebody else holds it, so no key would arrive anyway.
            return false;
        }
        for code in device.down().iter() {
            self.stale.set(code, true);
        }
        let lamps = device.lamps();
        if self.boards.is_empty() {
            self.told = 0;
            self.lock(false, false);
        }
        // The first keyboard may have no lamps: many mice say they are one, and so do the keys of a headset.
        let new = device.has_lamps() & !self.told;
        self.believe(lamps, new);
        self.told |= new;
        out.push(Event::Caps(self.lit(xkb::LED_NAME_CAPS)));
        self.boards.push(Board { device, down: KeySet::default(), lamps, grabbed });
        self.light();
        true
    }

    /// Whether anybody can type.
    pub fn is_empty(&self) -> bool {
        self.boards.is_empty()
    }

    /// The open devices, to wait on.
    pub fn devices(&self) -> impl Iterator<Item = &Device> {
        self.boards.iter().map(|b| &b.device)
    }

    /// Lets go of a keyboard that was unplugged. What was held on it comes up.
    pub fn remove(&mut self, path: &Path, out: &mut Vec<Event>) {
        if let Some(i) = self.boards.iter().position(|b| b.device.path() == path) {
            self.close(i, out);
        }
    }

    fn close(&mut self, i: usize, out: &mut Vec<Event>) {
        let board = self.boards.remove(i);
        for code in board.down.iter() {
            self.key(code, 0, out);
        }
        board.close();
    }

    /// Lets go of all keyboards, because the display belongs to somebody else now.
    pub fn close_all(&mut self, out: &mut Vec<Event>) {
        while !self.boards.is_empty() {
            self.close(0, out);
        }
        self.stale = KeySet::default();
    }

    /// Reads all keyboards.
    pub fn read(&mut self, out: &mut Vec<Event>, wishes: &mut Vec<Wish>) {
        let mut lamp = None;
        let mut i = 0;
        while i < self.boards.len() {
            let mut inputs = Vec::new();
            let alive = self.boards[i].device.read(|e| inputs.push(e)).is_ok();
            for input in inputs {
                match input {
                    Input::Key(code, value) => {
                        if value != 2 {
                            self.boards[i].down.set(code, value != 0);
                        }
                        if let Some(wish) = self.wish(code, value) {
                            wishes.push(wish);
                        } else {
                            self.key(code, value, out);
                        }
                    }
                    Input::Dropped => {
                        // Better a key too few than one that seems to be held for ever.
                        let down = std::mem::take(&mut self.boards[i].down);
                        for code in down.iter() {
                            self.key(code, 0, out);
                        }
                    }
                    Input::Lamp => lamp = Some(self.boards[i].device.path().to_owned()),
                }
            }
            if alive {
                i += 1;
            } else {
                self.close(i, out);
            }
        }
        if let Some(path) = lamp {
            self.follow(&path, out);
        }
    }

    /// Somebody else may have switched a lock and lit its lamp. What the lamp shows now counts, not each change on
    /// the way, or our own would come back as an echo.
    fn follow(&mut self, path: &Path, out: &mut Vec<Event>) {
        // The kernel switches when the key goes down, xkb when it comes up again: until then they may differ.
        if self.boards.iter().any(|b| b.down.has(key::CAPS_LOCK) || b.down.has(key::NUM_LOCK)) {
            return;
        }
        let Some(b) = self.boards.iter().find(|b| b.device.path() == path) else { return };
        if self.believe(b.device.lamps(), b.device.has_lamps()) {
            self.light();
            out.push(Event::Caps(self.lit(xkb::LED_NAME_CAPS)));
        }
    }

    fn wish(&self, code: u16, value: i32) -> Option<Wish> {
        let number = match code {
            key::F1..=key::F10 => code - key::F1 + 1,
            key::F11 | key::F12 => code - key::F11 + 11,
            _ => return None,
        };
        let mods = self.mods();
        (value == 1 && mods.ctrl && mods.alt).then_some(Wish::Terminal(number))
    }

    fn mods(&self) -> Mods {
        let on = |name| self.state.mod_name_is_active(name, xkb::STATE_MODS_EFFECTIVE);
        Mods {
            shift: on(xkb::MOD_NAME_SHIFT),
            ctrl: on(xkb::MOD_NAME_CTRL),
            alt: on(xkb::MOD_NAME_ALT),
            logo: on(xkb::MOD_NAME_LOGO),
        }
    }

    fn key(&mut self, number: u16, value: i32, out: &mut Vec<Event>) {
        if self.stale.has(number) {
            if value == 0 {
                self.stale.set(number, false);
            }
            return;
        }
        let at = keycode(number);
        if value == 2 && !self.state.get_keymap().key_repeats(at) {
            return;
        }
        let digit = self.digit(at);
        let sym = digit.unwrap_or_else(|| self.state.key_get_one_sym(at));
        let mods = self.mods();
        let mut text = None;
        if value != 0 {
            text = match self.combine(sym) {
                Combined::No => {
                    typed(Some(digit.map_or_else(|| self.state.key_get_utf8(at), |_| xkb::keysym_to_utf8(sym))))
                }
                Combined::Pending => None,
                Combined::Text(t) => typed(Some(t)),
            };
            if mods.ctrl || mods.alt || mods.logo {
                text = None;
            }
        }
        let press = match value {
            0 => Press::Up,
            2 => Press::Repeat,
            _ => Press::Down,
        };
        let (caps, num) = (self.lit(xkb::LED_NAME_CAPS), self.lit(xkb::LED_NAME_NUM));
        if value != 2 {
            self.state.update_key(at, if value == 0 { KeyDirection::Up } else { KeyDirection::Down });
        }
        out.push(Event::Key(Key { code: code(sym), text, mods, press }));
        if (caps, num) != (self.lit(xkb::LED_NAME_CAPS), self.lit(xkb::LED_NAME_NUM)) {
            self.light();
            out.push(Event::Caps(self.lit(xkb::LED_NAME_CAPS)));
        }
        let group = self.state.serialize_layout(xkb::STATE_LAYOUT_EFFECTIVE);
        if group != self.group {
            self.group = group;
            out.push(self.layout());
        }
    }

    /// What a key of the number pad writes with Num Lock, while it would move the caret without.
    fn digit(&self, at: Keycode) -> Option<Keysym> {
        let moves = Keysym::KP_Home.raw()..=Keysym::KP_Delete.raw();
        if !self.digits || !moves.contains(&self.state.key_get_one_sym(at).raw()) {
            return None;
        }
        let map = self.state.get_keymap();
        match map.key_get_syms_by_level(at, self.state.key_get_layout(at), 1) {
            [one] => Some(*one),
            _ => None,
        }
    }

    fn light(&self) {
        let lamps = self.locks();
        for b in self.boards.iter().filter(|b| b.device.lamps() != (lamps & b.device.has_lamps())) {
            b.device.light(lamps);
        }
    }

    /// Joins an accent with the letter that follows. The table is read when the first accent is typed.
    fn combine(&mut self, sym: Keysym) -> Combined {
        let starts = (0xfe50..=0xfe93).contains(&sym.raw()) || sym == Keysym::Multi_key;
        if self.compose.is_none() {
            if !starts || self.no_compose {
                return Combined::No;
            }
            let flags = compose::COMPILE_NO_FLAGS;
            let Ok(table) = compose::Table::new_from_locale(&self.context, OsStr::new("tr_TR.UTF-8"), flags) else {
                self.no_compose = true;
                return Combined::No;
            };
            self.compose = Some(compose::State::new(&table, compose::STATE_NO_FLAGS));
        }
        let Some(state) = &mut self.compose else { return Combined::No };
        state.feed(sym);
        match state.status() {
            compose::Status::Nothing => Combined::No,
            compose::Status::Composing => Combined::Pending,
            compose::Status::Composed => {
                let text = state.utf8().unwrap_or_default();
                state.reset();
                Combined::Text(text)
            }
            compose::Status::Cancelled => {
                state.reset();
                Combined::Pending
            }
        }
    }
}

enum Combined {
    No,
    Pending,
    Text(String),
}

impl Board {
    fn close(self) {
        if self.device.lamps() != self.lamps {
            self.device.light(self.lamps);
        }
        if self.grabbed {
            let _ = self.device.grab(false);
        }
    }
}

impl Drop for Keyboards {
    fn drop(&mut self) {
        self.close_all(&mut Vec::new());
    }
}

fn keycode(number: u16) -> Keycode {
    Keycode::new(u32::from(number) + 8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Code;

    const KP: [(u16, char); 11] = [
        (71, '7'),
        (72, '8'),
        (73, '9'),
        (75, '4'),
        (76, '5'),
        (77, '6'),
        (79, '1'),
        (80, '2'),
        (81, '3'),
        (82, '0'),
        (83, ','),
    ];

    fn board(layout: &str) -> Keyboards {
        Keyboards::new(Access::default(), layout, "").expect("xkb has its layouts")
    }

    fn typed_by(k: &mut Keyboards, code: u16) -> (Code, Option<String>) {
        let mut out = Vec::new();
        k.key(code, 1, &mut out);
        k.key(code, 0, &mut out);
        let Some(Event::Key(key)) = out.into_iter().next() else { panic!("a key says something") };
        (key.code, key.text)
    }

    #[test]
    fn the_number_pad_writes_digits_without_num_lock() {
        for layout in ["tr", "us"] {
            let mut k = board(layout);
            assert_eq!(typed_by(&mut k, 79), (Code::End, None), "as everywhere else");
            k.digits = true;
            for num in [false, true] {
                k.lock(false, num);
                for (code, digit) in &KP[..10] {
                    assert_eq!(
                        typed_by(&mut k, *code),
                        (Code::Char(*digit), Some(digit.to_string())),
                        "{layout} {num}"
                    );
                }
                let (_, point) = typed_by(&mut k, KP[10].0);
                assert!(matches!(point.as_deref(), Some("," | ".")), "{layout} {num}: {point:?}");
                // The arrows and Home beside it stay what they are.
                assert_eq!(typed_by(&mut k, 105), (Code::Left, None));
                assert_eq!(typed_by(&mut k, 102), (Code::Home, None));
            }
        }
    }

    #[test]
    fn lamps_say_which_locks_are_on() {
        let mut k = board("tr");
        assert!(k.believe(led::CAPS, led::CAPS | led::NUM));
        assert_eq!((k.locks(), typed_by(&mut k, 23).1.as_deref()), (led::CAPS, Some("I")));
        assert!(!k.believe(0, 0), "a keyboard without lamps knows nothing");
        assert!(!k.believe(0, led::NUM));
        assert_eq!(k.locks(), led::CAPS);
        assert!(k.believe(led::NUM, led::CAPS | led::NUM));
        assert_eq!(k.locks(), led::NUM);
        let mut out = Vec::new();
        assert!(k.set_layout("us", "", &mut out));
        assert_eq!(k.locks(), led::NUM, "another layout changes nothing about it");
    }
}
