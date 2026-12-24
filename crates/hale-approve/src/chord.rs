//! Ctrl+Alt+Shift+Esc.
//!
//! No program can keep these keys from the kernel, so whoever presses them knows that the screen that opens is
//! the real one. The other way round it takes more: a program can write into a keyboard when it may open its
//! device for writing, and can make one up. So only keyboards count that root alone may write to and that no
//! program made, see [`Doubt`](hale_ui::kms::Doubt), and the keeper looks at that again whenever the four are
//! complete.

use hale_ui::kms::evdev::{KeySet, key};

const PARTS: [&[u16]; 4] = [
    &[key::LEFT_CTRL, key::RIGHT_CTRL],
    &[key::LEFT_ALT, key::RIGHT_ALT],
    &[key::LEFT_SHIFT, key::RIGHT_SHIFT],
    &[key::ESC],
];

/// The keys that matter; the kernel is asked to pass on nothing else.
pub fn keys() -> KeySet {
    KeySet::of(&PARTS.concat())
}

/// Follows the four keys on all keyboards together.
#[derive(Default)]
pub struct Chord {
    boards: Vec<(usize, KeySet)>,
}

impl Chord {
    fn board(&mut self, board: usize) -> &mut KeySet {
        let at = self.boards.iter().position(|b| b.0 == board).unwrap_or_else(|| {
            self.boards.push((board, KeySet::default()));
            self.boards.len() - 1
        });
        &mut self.boards[at].1
    }

    /// Whether all four are held.
    pub fn is_held(&self) -> bool {
        PARTS.iter().all(|part| part.iter().any(|k| self.boards.iter().any(|b| b.1.has(*k))))
    }

    /// Whether at least one of the four is held.
    pub fn is_begun(&self) -> bool {
        self.boards.iter().any(|b| !b.1.is_empty())
    }

    /// A key went down (1), came up (0) or repeats (2). True when going down completed the four.
    pub fn key(&mut self, board: usize, code: u16, value: i32) -> bool {
        let before = self.is_held();
        if value != 2 {
            self.board(board).set(code, value != 0);
        }
        value == 1 && !before && self.is_held()
    }

    /// Takes over what is really held, after keys went elsewhere for a while. This alone opens nothing.
    pub fn now_held(&mut self, board: usize, down: &KeySet) {
        let mut ours = KeySet::default();
        keys().iter().filter(|k| down.has(*k)).for_each(|k| ours.set(k, true));
        *self.board(board) = ours;
    }

    /// Whether one of the four is held on this keyboard.
    pub fn uses(&self, board: usize) -> bool {
        self.boards.iter().any(|b| b.0 == board && !b.1.is_empty())
    }

    /// A keyboard was unplugged.
    pub fn forget(&mut self, board: usize) {
        self.boards.retain(|b| b.0 != board);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use key::*;

    fn press(chord: &mut Chord, codes: &[u16]) -> Vec<bool> {
        codes.iter().map(|c| chord.key(0, *c, 1)).collect()
    }

    #[test]
    fn four_keys_open_it_once() {
        let mut c = Chord::default();
        assert_eq!(press(&mut c, &[LEFT_CTRL, LEFT_ALT, LEFT_SHIFT, ESC]), [false, false, false, true]);
        assert!(!c.key(0, ESC, 2), "a repeating key is not a new one");
        assert!(!c.key(0, RIGHT_CTRL, 1), "it is complete already");
        assert!(!c.key(0, ESC, 0));
        assert!(c.key(0, ESC, 1), "again after Esc came up");
    }

    #[test]
    fn the_order_and_the_side_do_not_matter() {
        let mut c = Chord::default();
        assert_eq!(press(&mut c, &[ESC, RIGHT_SHIFT, RIGHT_ALT, RIGHT_CTRL]), [false, false, false, true]);
    }

    #[test]
    fn three_keys_are_not_enough() {
        for missing in 0..4 {
            let mut c = Chord::default();
            let mut all = vec![LEFT_CTRL, LEFT_ALT, LEFT_SHIFT, ESC];
            all.remove(missing);
            all.push(CAPS_LOCK);
            assert!(!press(&mut c, &all).contains(&true), "without number {missing}");
        }
        let mut c = Chord::default();
        press(&mut c, &[LEFT_CTRL, LEFT_ALT, LEFT_SHIFT]);
        c.key(0, LEFT_ALT, 0);
        assert!(!c.key(0, ESC, 1), "Alt was let go before");
    }

    #[test]
    fn two_keyboards_work_together_until_one_is_gone() {
        let mut c = Chord::default();
        c.key(1, LEFT_CTRL, 1);
        c.key(1, LEFT_ALT, 1);
        c.key(2, LEFT_SHIFT, 1);
        assert!(c.key(2, ESC, 1));
        assert!(c.uses(1) && c.uses(2) && !c.uses(3));
        c.forget(1);
        assert!(!c.is_held() && !c.uses(1));
        c.key(2, ESC, 0);
        assert!(!c.key(2, ESC, 1), "Ctrl and Alt went away with their keyboard");
    }

    #[test]
    fn what_was_missed_is_caught_up_without_opening() {
        let mut c = Chord::default();
        press(&mut c, &[LEFT_CTRL, LEFT_ALT, LEFT_SHIFT, ESC]);
        // The screen took the keyboard; everything was let go meanwhile.
        c.now_held(0, &KeySet::default());
        assert!(!c.key(0, ESC, 1), "nothing stays pressed for ever");
        c.now_held(0, &KeySet::of(&[LEFT_CTRL, LEFT_ALT, LEFT_SHIFT, ESC, CAPS_LOCK]));
        assert!(c.is_held());
        assert!(!c.key(0, LEFT_SHIFT, 2));
        assert!(!keys().has(CAPS_LOCK));
    }
}
