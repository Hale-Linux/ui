//! State that belongs to the screen and not to the program: focus, carets, scroll positions.

use crate::env::Id;
use std::collections::HashMap;

/// Where the caret stands; `mark` is the other end of a selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Caret {
    pub at: usize,
    pub mark: usize,
}

impl Caret {
    pub fn range(&self) -> std::ops::Range<usize> {
        self.at.min(self.mark)..self.at.max(self.mark)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ListState {
    pub cursor: usize,
    pub scroll: f32,
    pub typed: String,
    pub typed_at: f64,
}

impl ListState {
    /// Starts at the chosen row, in the middle of the list where possible.
    pub fn new(selected: Option<usize>, row: f32, height: f32) -> Self {
        let cursor = selected.unwrap_or(0);
        let scroll = (cursor as f32 * row - (height - row) / 2.0).max(0.0);
        Self { cursor, scroll, ..Self::default() }
    }

    /// Scrolls just enough to see the cursor.
    pub fn follow(&mut self, row: f32, height: f32) {
        let top = self.cursor as f32 * row;
        self.scroll = self.scroll.min(top).max(top + row - height).max(0.0);
    }
}

#[derive(Debug, Default)]
pub(crate) struct Ui {
    /// The last thing used was the keyboard, so the focus is shown.
    pub keys: bool,
    pub carets: HashMap<Id, Caret>,
    /// How far a long text in a field is moved to the left, in device pixels.
    pub slides: HashMap<Id, f32>,
    pub scrolls: HashMap<Id, f32>,
    pub lists: HashMap<Id, ListState>,
    pub hover_row: Option<(Id, usize)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_opens_at_the_chosen_row_and_follows_the_cursor() {
        let mut s = ListState::new(Some(20), 40.0, 200.0);
        assert_eq!(s.scroll, 720.0);
        s.cursor = 0;
        s.follow(40.0, 200.0);
        assert_eq!(s.scroll, 0.0);
        s.cursor = 9;
        s.follow(40.0, 200.0);
        assert_eq!(s.scroll, 200.0);
    }
}
