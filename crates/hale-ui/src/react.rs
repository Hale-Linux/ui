//! How a page reacts to keys and the pointer.

use crate::{
    app::App,
    emit::{What, meant},
    engine::Engine,
    env::Id,
    input::{Code, Key, Press},
    node::{InputFn, Value},
    secret::Secret,
    ui::{Caret, ListState},
};

/// Letters typed within this time belong to one word when looking for a row.
const WORD: f64 = 1000.0;

/// What a component did with a key.
enum Done<M> {
    No,
    Yes,
    Send(M),
    /// Go to the next (`1`) or previous (`-1`) component.
    Step(i32),
}

impl<A: App> Engine<A> {
    pub(crate) fn on_key(&mut self, key: &Key) {
        if key.press == Press::Up {
            self.tell_key(key);
            return;
        }
        self.ui.keys = true;
        let done = match self.env.focus {
            Some(id) => self.focused_key(id, key),
            None => Done::No,
        };
        match done {
            Done::Yes => return,
            Done::Send(msg) => return self.send(msg),
            Done::Step(by) => return self.step(by),
            Done::No => {}
        }
        match key.code {
            Code::Tab if !key.mods.ctrl && !key.mods.alt => self.step(if key.mods.shift { -1 } else { 1 }),
            Code::Enter if key.press == Press::Down => {
                let main = self.screens.get(self.active()).and_then(|s| {
                    s.regions
                        .iter()
                        .rev()
                        .find(|r| matches!(&r.what, What::Press { main: true, on: Some(_), .. }))
                        .map(|r| r.id)
                });
                match main {
                    Some(id) => self.activate(id, true),
                    None => self.tell_key(key),
                }
            }
            Code::PageUp | Code::PageDown if self.scroll_page(key.code) => {}
            _ => self.tell_key(key),
        }
    }

    fn focused_key(&mut self, id: Id, key: &Key) -> Done<A::Msg> {
        let Some(region) = self.region(id) else { return Done::No };
        let view = region.rect.h;
        match &region.what {
            What::Press { .. } => match key.code {
                Code::Enter | Code::Space if key.press == Press::Down => {
                    self.activate(id, true);
                    Done::Yes
                }
                Code::Enter | Code::Space => Done::Yes,
                Code::Left | Code::Up => Done::Step(-1),
                Code::Right | Code::Down => Done::Step(1),
                _ => Done::No,
            },
            What::Edit { .. } => self.edit_key(id, key),
            What::List { len, row, state, on_pick, follow, names } => {
                let (len, row, mut state, follow) = (*len, *row, state.clone(), *follow);
                let page = ((view / row) as usize).max(2) - 1;
                let before = state.cursor;
                match key.code {
                    Code::Up => state.cursor = before.saturating_sub(1),
                    Code::Down => state.cursor = (before + 1).min(len - 1),
                    Code::PageUp => state.cursor = before.saturating_sub(page),
                    Code::PageDown => state.cursor = (before + page).min(len - 1),
                    Code::Home => state.cursor = 0,
                    Code::End => state.cursor = len - 1,
                    Code::Space if state.typed.is_empty() || self.env.now - state.typed_at > WORD => {
                        return Done::Send(on_pick(before));
                    }
                    Code::Char(_) | Code::Space if !key.mods.ctrl && !key.mods.alt => {
                        if self.env.now - state.typed_at > WORD {
                            state.typed.clear();
                        }
                        state.typed.push_str(key.text.as_deref().unwrap_or_default());
                        state.typed_at = self.env.now;
                        let lang = self.env.lang;
                        let wanted = plain(&state.typed);
                        let starts = |i: &usize| plain(names(*i).get(lang)).starts_with(&wanted);
                        state.cursor = (before..len).chain(0..before).find(starts).unwrap_or(before);
                    }
                    _ => return Done::No,
                }
                state.follow(row, view);
                let msg = (follow && state.cursor != before).then(|| on_pick(state.cursor));
                self.ui.lists.insert(id, state);
                msg.map_or(Done::Yes, Done::Send)
            }
            What::Scroll { far, page, .. } => {
                let (far, page) = (*far, *page);
                let now = self.ui.scrolls.get(&id).copied().unwrap_or(0.0);
                let to = match key.code {
                    Code::Up => now - 48.0,
                    Code::Down => now + 48.0,
                    Code::PageUp => now - page * 0.9,
                    Code::PageDown | Code::Space => now + page * 0.9,
                    Code::Home => 0.0,
                    Code::End => far,
                    _ => return Done::No,
                };
                self.ui.scrolls.insert(id, to.clamp(0.0, far));
                Done::Yes
            }
        }
    }

    fn edit_key(&mut self, id: Id, key: &Key) -> Done<A::Msg> {
        let Some(What::Edit { value, on_input, on_submit, limit, .. }) = self.region(id).map(|r| &r.what) else {
            return Done::No;
        };
        let text = match value {
            Value::Plain(v) => v.as_str(),
            Value::Hidden(v, _) => v.reveal(),
        };
        let mut caret = self.ui.carets.get(&id).copied().unwrap_or(Caret { at: text.len(), mark: text.len() });
        caret.at = floor(text, caret.at);
        caret.mark = floor(text, caret.mark);
        let whole = key.mods.ctrl;
        let left = if whole { word(text, caret.at, -1) } else { before(text, caret.at) };
        let right = if whole { word(text, caret.at, 1) } else { after(text, caret.at) };
        let mut change: Option<(std::ops::Range<usize>, &str)> = None;
        let typed = key
            .text
            .as_deref()
            .filter(|t| !key.mods.ctrl && !key.mods.alt && !key.mods.logo && !t.chars().any(char::is_control));
        match key.code {
            Code::Left if !caret.range().is_empty() && !key.mods.shift => caret.at = caret.range().start,
            Code::Right if !caret.range().is_empty() && !key.mods.shift => caret.at = caret.range().end,
            Code::Left => caret.at = left,
            Code::Right => caret.at = right,
            Code::Home => caret.at = 0,
            Code::End => caret.at = text.len(),
            Code::Char('a' | 'A') if key.mods.ctrl => {
                self.ui.carets.insert(id, Caret { at: text.len(), mark: 0 });
                return Done::Yes;
            }
            Code::Backspace | Code::Delete if !caret.range().is_empty() => change = Some((caret.range(), "")),
            Code::Backspace => change = Some((left..caret.at, "")),
            Code::Delete => change = Some((caret.at..right, "")),
            Code::Enter => return on_submit.clone().map_or(Done::No, Done::Send),
            Code::Up => return Done::Step(-1),
            Code::Down => return Done::Step(1),
            _ => match typed {
                Some(t) => change = Some((caret.range(), t)),
                None => return Done::No,
            },
        }
        let Some((range, new)) = change else {
            if !key.mods.shift {
                caret.mark = caret.at;
            }
            self.ui.carets.insert(id, caret);
            return Done::Yes;
        };
        let room = limit.saturating_sub(text[..range.start].chars().count() + text[range.end..].chars().count());
        let new: String = new.chars().take(room).collect();
        if range.is_empty() && new.is_empty() {
            return Done::Yes;
        }
        let at = range.start + new.len();
        let mut next = String::with_capacity(text.len() + new.len());
        next.push_str(&text[..range.start]);
        next.push_str(&new);
        next.push_str(&text[range.end..]);
        let msg = match on_input {
            InputFn::Plain(f) => f(next),
            InputFn::Hidden(f) => f(Secret::new(next)),
        };
        self.ui.carets.insert(id, Caret { at, mark: at });
        Done::Send(msg)
    }

    /// Moves the focus along the page, round and round.
    fn step(&mut self, by: i32) {
        let Some(screen) = self.screens.get(self.active()) else { return };
        let stops: Vec<Id> = screen.regions.iter().filter(|r| r.stops()).map(|r| r.id).collect();
        if stops.is_empty() {
            return;
        }
        let at = self.env.focus.and_then(|f| stops.iter().position(|s| *s == f));
        let next = match at {
            Some(i) => (i as i32 + by).rem_euclid(stops.len() as i32) as usize,
            None if by > 0 => 0,
            None => stops.len() - 1,
        };
        self.focus_on(stops[next]);
    }

    /// Gives a component the focus and scrolls it into view.
    pub(crate) fn focus_on(&mut self, id: Id) {
        self.env.focus = Some(id);
        let Some(region) = self.region(id) else { return };
        if let What::Edit { value, .. } = &region.what {
            let end = match value {
                Value::Plain(v) => v.len(),
                Value::Hidden(v, _) => v.reveal().len(),
            };
            let all = Caret { at: end, mark: if matches!(value, Value::Plain(_)) { 0 } else { end } };
            self.ui.carets.insert(id, all);
            return;
        }
        let Some(area) = region.inside else { return };
        let (rect, Some(outer)) = (region.rect, self.region(area)) else { return };
        let What::Scroll { most, far, .. } = outer.what else { return };
        let now = self.ui.scrolls.get(&area).copied().unwrap_or(0.0).min(most);
        let (above, below) = (rect.y - outer.rect.y - 16.0, rect.y + rect.h + 16.0 - outer.rect.y - outer.rect.h);
        let to = if above < 0.0 {
            now + above
        } else if below > 0.0 {
            now + below
        } else {
            now
        };
        self.ui.scrolls.insert(area, to.clamp(0.0, far));
    }

    /// Presses something, or starts holding it when that is what it takes.
    pub(crate) fn activate(&mut self, id: Id, by_key: bool) {
        let Some(What::Press { on: Some(on), hold, .. }) = self.region(id).map(|r| &r.what) else { return };
        let (on, hold) = (on.clone(), *hold);
        if hold > 0.0 { self.begin_hold(id, hold, by_key) } else { self.send(on) }
    }

    fn scroll_page(&mut self, code: Code) -> bool {
        let Some(screen) = self.screens.get(self.active()) else { return false };
        let area = screen.regions.iter().find_map(|r| match r.what {
            What::Scroll { far, page, .. } if far > 0.5 => Some((r.id, far, page)),
            _ => None,
        });
        let Some((id, far, page)) = area else { return false };
        let by = if code == Code::PageUp { -0.9 } else { 0.9 } * page;
        let now = self.ui.scrolls.get(&id).copied().unwrap_or(0.0);
        self.ui.scrolls.insert(id, (now + by).clamp(0.0, far));
        true
    }

    /// The component under a point, and the row when it is a list.
    fn under(&self, screen: usize, x: f32, y: f32) -> Option<(Id, Option<usize>)> {
        let hit = |r: &&crate::emit::Region<A::Msg>| r.clip.contains(x, y) && !matches!(r.what, What::Scroll { .. });
        let region = self.screens.get(screen)?.regions.iter().rev().find(hit)?;
        let row = match &region.what {
            What::List { row, state, len, .. } => {
                Some(((y - region.rect.y + state.scroll) / row) as usize).filter(|i| i < len)
            }
            _ => None,
        };
        Some((region.id, row))
    }

    pub(crate) fn on_move(&mut self, screen: usize, x: f32, y: f32) {
        self.pointer = Some((screen, x, y));
        let under = self.under(screen, x, y);
        self.env.hover = under.map(|u| u.0);
        self.ui.hover_row = under.and_then(|u| u.1.map(|r| (u.0, r)));
        if self.env.down.is_some() && self.env.down != self.env.hover && self.hold.is_some_and(|h| !h.by_key) {
            self.end_hold();
        }
        if let (Some(id), Some(at)) = (self.env.down, self.letter_at(x)) {
            self.ui.carets.entry(id).or_default().at = at;
        }
    }

    pub(crate) fn on_button(&mut self, down: bool) {
        let Some((screen, x, y)) = self.pointer else { return };
        if !down {
            let was = self.env.down.take();
            if self.hold.is_some_and(|h| !h.by_key) {
                self.end_hold();
            } else if let Some(id) = was.filter(|id| self.env.hover == Some(*id)) {
                self.activate(id, false);
            }
            return;
        }
        let Some((id, row)) = self.under(screen, x, y) else { return };
        if !self.region(id).is_some_and(crate::emit::Region::stops) {
            return;
        }
        self.ui.keys = false;
        self.env.down = Some(id);
        self.env.focus = Some(id);
        let Some(region) = self.region(id) else { return };
        match &region.what {
            What::Press { hold, .. } if *hold > 0.0 => self.begin_hold(id, *hold, false),
            What::Edit { .. } => {
                let at = self.letter_at(x).unwrap_or(0);
                self.ui.carets.insert(id, Caret { at, mark: at });
            }
            What::List { state, on_pick, .. } => {
                if let Some(row) = row {
                    let msg = on_pick(row);
                    self.ui.lists.insert(id, ListState { cursor: row, ..state.clone() });
                    self.send(msg);
                }
            }
            _ => {}
        }
    }

    /// The place in the text of the pressed field that is nearest to `x`.
    fn letter_at(&self, x: f32) -> Option<usize> {
        let region = self.region(self.env.down?)?;
        let What::Edit { value, text, slide, .. } = &region.what else { return None };
        let empty = match value {
            Value::Plain(v) => v.is_empty(),
            Value::Hidden(v, _) => v.is_empty(),
        };
        let at = (x - region.rect.x) * self.env.scale + slide;
        Some(if empty { 0 } else { meant(value, text.byte_at(at)) })
    }

    pub(crate) fn on_scroll(&mut self, by: f32) {
        let Some((screen, x, y)) = self.pointer else { return };
        let Some(s) = self.screens.get(screen) else { return };
        let hit = s.regions.iter().rev().find_map(|r| match &r.what {
            _ if !r.clip.contains(x, y) => None,
            What::Scroll { far, .. } if *far > 0.0 => Some((r.id, *far, None)),
            What::List { len, row, state, .. } if *len as f32 * row > r.rect.h => {
                Some((r.id, *len as f32 * row - r.rect.h, Some(state.clone())))
            }
            _ => None,
        });
        match hit {
            Some((id, most, Some(mut state))) => {
                state.scroll = (state.scroll + by).clamp(0.0, most);
                self.ui.lists.insert(id, state);
            }
            Some((id, most, None)) => {
                let now = self.ui.scrolls.get(&id).copied().unwrap_or(0.0);
                self.ui.scrolls.insert(id, (now + by).clamp(0.0, most));
            }
            None => {}
        }
        self.on_move(screen, x, y);
    }
}

fn floor(text: &str, mut i: usize) -> usize {
    i = i.min(text.len());
    while !text.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn before(text: &str, i: usize) -> usize {
    text[..i].char_indices().next_back().map_or(0, |c| c.0)
}

fn after(text: &str, i: usize) -> usize {
    text[i..].chars().next().map_or(i, |c| i + c.len_utf8())
}

/// The next word edge to the left (`-1`) or right.
fn word(text: &str, mut i: usize, way: i32) -> usize {
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    if way < 0 {
        while i > 0 && !letter(text[..i].chars().next_back()) {
            i = before(text, i);
        }
        while i > 0 && letter(text[..i].chars().next_back()) {
            i = before(text, i);
        }
    } else {
        while i < text.len() && !letter(text[i..].chars().next()) {
            i = after(text, i);
        }
        while i < text.len() && letter(text[i..].chars().next()) {
            i = after(text, i);
        }
    }
    i
}

/// Letters without case and without the marks that are hard to type on another layout.
pub(crate) fn plain(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            match c {
                'İ' | 'I' | 'ı' => 'i',
                'ş' | 'Ş' => 's',
                'ğ' | 'Ğ' => 'g',
                'ü' | 'Ü' | 'û' => 'u',
                'ö' | 'Ö' => 'o',
                'ç' | 'Ç' => 'c',
                'â' | 'Â' => 'a',
                'î' | 'Î' => 'i',
                c => c,
            }
            .to_lowercase()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_letters_are_found_in_turkish_text() {
        let s = "ışık sönük";
        assert_eq!(before(s, 4), 2);
        assert_eq!(after(s, 0), 2);
        assert_eq!(word(s, s.len(), -1), 8);
        assert_eq!(word(s, 0, 1), 7);
        assert_eq!(floor(s, 1), 0);
        assert_eq!(plain("İstanbul IĞDIR"), "istanbul igdir");
    }
}
