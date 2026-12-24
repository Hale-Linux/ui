//! Languages beside Turkish and English. The screens are written in those two; a [`Tongue`] knows how to
//! say the English texts in a third language, also when a name or a number stands in the middle.

use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap},
    sync::{Mutex, PoisonError},
};

/// A third language: what the English texts are in it.
#[derive(Debug)]
pub struct Tongue {
    code: String,
    whole: HashMap<String, String>,
    /// Texts with gaps, the ones with the most words of their own first.
    gaps: Vec<Gaps>,
    missing: Mutex<BTreeSet<String>>,
}

/// `{} of {} free` and its translation, where `{1}` may stand before `{0}`.
#[derive(Debug)]
struct Gaps {
    parts: Vec<String>,
    /// Which gaps take nothing but a number.
    counts: Vec<bool>,
    to: String,
    /// Letters outside the gaps.
    own: usize,
}

/// Fewer letters than this, as in `{} and {}`, join words but do not make a sentence.
const JOINT: usize = 6;
/// Texts inside texts inside texts end here.
const DEEP: u8 = 4;

impl Tongue {
    /// The language `code`, such as `de`, with pairs of an English text and its translation. `{}` stands
    /// for anything and `{#}` for a whole number only, so that `{#} partitions` does not swallow a sentence
    /// that ends in “2 partitions”; the translation names the gaps `{}` in the same order, or `{0}`, `{1}` in another.
    pub fn new<E: Into<String>, T: Into<String>>(code: &str, pairs: impl IntoIterator<Item = (E, T)>) -> Self {
        let (mut whole, mut gaps) = (HashMap::new(), Vec::new());
        for (en, to) in pairs {
            let (en, to) = (en.into(), to.into());
            if en.contains("{}") || en.contains("{#}") {
                let counts: Vec<bool> = en.match_indices('{').map(|(at, _)| en[at..].starts_with("{#}")).collect();
                let parts: Vec<String> = en.replace("{#}", "{}").split("{}").map(str::to_owned).collect();
                let own = parts.iter().map(|p| p.chars().filter(|c| c.is_alphabetic()).count()).sum();
                gaps.push(Gaps { parts, counts, to, own });
            } else {
                whole.insert(en, to);
            }
        }
        gaps.sort_by_key(|g| std::cmp::Reverse((g.own, g.parts.iter().map(String::len).sum::<usize>())));
        Self { code: code.to_owned(), whole, gaps, missing: Mutex::default() }
    }

    /// The code of the language: `de`.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The English text in this language; the text itself when nobody translated it.
    pub fn say<'a>(&self, en: &'a str) -> Cow<'a, str> {
        match self.find(en, 0) {
            Some(text) => text.into(),
            None => en.into(),
        }
    }

    /// The same for a sentence of a page: remembers when there is no translation.
    pub(crate) fn sentence<'a>(&self, en: &'a str) -> Cow<'a, str> {
        match self.find(en, 0) {
            Some(text) => text.into(),
            None => {
                if en.chars().any(char::is_alphabetic) {
                    self.missing.lock().unwrap_or_else(PoisonError::into_inner).insert(en.to_owned());
                }
                en.into()
            }
        }
    }

    /// The texts that were shown without a translation, for tests.
    pub fn missing(&self) -> Vec<String> {
        self.missing.lock().unwrap_or_else(PoisonError::into_inner).iter().cloned().collect()
    }

    fn find(&self, en: &str, depth: u8) -> Option<String> {
        if let Some(text) = self.whole.get(en) {
            return Some(text.clone());
        }
        if depth > DEEP {
            return None;
        }
        let strong = self.gaps.iter().take_while(|g| g.own >= JOINT);
        if let Some(text) = strong.clone().find_map(|g| self.fill(g, en, depth)) {
            return Some(text);
        }
        // Several sentences one after the other, each known by itself.
        for (at, _) in en.match_indices(". ") {
            if let (Some(first), Some(rest)) = (self.find(&en[..=at], DEEP), self.find(&en[at + 2..], depth + 1)) {
                return Some(format!("{first} {rest}"));
            }
        }
        let weak = self.gaps.iter().skip(strong.count());
        weak.into_iter().find_map(|g| self.fill(g, en, depth))
    }

    fn fill(&self, gaps: &Gaps, en: &str, depth: u8) -> Option<String> {
        let (first, last) = (gaps.parts.first()?, gaps.parts.last()?);
        let mut rest = en.strip_prefix(first.as_str())?;
        let mut found: Vec<&str> = Vec::new();
        for part in &gaps.parts[1..gaps.parts.len() - 1] {
            let at = rest.find(part.as_str())?;
            found.push(&rest[..at]);
            rest = &rest[at + part.len()..];
        }
        found.push(rest.strip_suffix(last.as_str())?);
        // A joint in the middle of a long sentence joins nothing.
        let long = |f: &&str| f.is_empty() || gaps.own < JOINT && f.split(' ').count() > 6;
        let number = |f: &str| f.bytes().all(|b| b.is_ascii_digit());
        if found.iter().any(long) || found.iter().zip(&gaps.counts).any(|(f, count)| *count && !number(f)) {
            return None;
        }
        let words: Vec<String> = found.iter().map(|f| self.inside(f, depth + 1)).collect();
        let mut out = String::with_capacity(gaps.to.len() + en.len());
        let (mut rest, mut next) = (gaps.to.as_str(), 0);
        while let Some(at) = rest.find('{') {
            let end = at + rest[at..].find('}')?;
            out.push_str(&rest[..at]);
            let number = if end == at + 1 { next } else { rest[at + 1..end].parse().ok()? };
            out.push_str(words.get(number)?);
            next = number + 1;
            rest = &rest[end + 1..];
        }
        out.push_str(rest);
        Some(out)
    }

    /// What stands in a gap: a number, a name, or words that are known themselves.
    fn inside(&self, text: &str, depth: u8) -> String {
        if let Some(found) = self.find(text, depth) {
            return found;
        }
        // Everybody but the English writes 1,4.
        if let Some((a, b)) = text.split_once('.')
            && [a, b].iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        {
            return format!("{a},{b}");
        }
        if depth <= DEEP && text.contains(", ") {
            return text.split(", ").map(|t| self.inside(t, DEEP + 1)).collect::<Vec<_>>().join(", ");
        }
        text.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn german() -> Tongue {
        Tongue::new(
            "de",
            [
                ("Continue", "Weiter"),
                ("Windows", "Windows"),
                ("{#} partitions", "{} Partitionen"),
                ("Nothing was written.", "Es wurde nichts geschrieben."),
                ("The disk is full.", "Die Platte ist voll."),
                ("{} and {}", "{} und {}"),
                ("{}\u{a0}GB", "{}\u{a0}GB"),
                ("{} of {} stay free", "Von {1} bleiben {0} frei"),
                ("This will be erased: {}.", "Das wird gelöscht: {}."),
            ],
        )
    }

    #[test]
    fn names_and_numbers_keep_their_place() {
        let de = german();
        assert_eq!(de.say("Continue"), "Weiter");
        assert_eq!(de.say("1.4\u{a0}GB of 2\u{a0}GB stay free"), "Von 2\u{a0}GB bleiben 1,4\u{a0}GB frei");
        assert_eq!(
            de.say("This will be erased: Windows, Photos and 2 partitions."),
            "Das wird gelöscht: Windows, Photos und 2 Partitionen."
        );
        assert_eq!(
            de.say("Nothing was written. The disk is full."),
            "Es wurde nichts geschrieben. Die Platte ist voll."
        );
    }

    #[test]
    fn what_nobody_translated_stays_and_is_remembered() {
        let de = german();
        let long = "Neither you nor we nor any shop can open them and there is no other way to do it.";
        assert_eq!(de.sentence(long), long);
        assert_eq!(de.sentence("12:30"), "12:30");
        assert_eq!(de.say("Hello"), "Hello");
        assert_eq!(de.missing(), [long]);
    }

    #[test]
    fn nonsense_does_no_harm() {
        let odd =
            Tongue::new("xx", [("{}{}", "{9}"), ("{#", "{#}"), ("{ {#}", "{}"), ("a {} b", "{x"), ("{} and {}", "{")]);
        for text in ["", "a", "a  b", "a c b", "x and y", "{}", ". . . ", "ı and ş. ğ", "{ 1"] {
            odd.say(text);
        }
    }
}
