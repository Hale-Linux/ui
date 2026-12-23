//! A password while it is being typed.

use std::{fmt, sync::Arc};
use zeroize::Zeroizing;

/// Text that is wiped from memory when the last copy goes away, and that never shows up in logs. It can
/// be handed to another thread, for the program that checks it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(Arc<Zeroizing<String>>);

impl Secret {
    /// Takes over a text.
    pub fn new(text: String) -> Self {
        Self(Arc::new(Zeroizing::new(text)))
    }

    /// The text itself. Copy it as rarely as possible.
    pub fn reveal(&self) -> &str {
        &self.0
    }

    /// Whether nothing was typed yet.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Number of letters.
    pub fn len(&self) -> usize {
        self.0.chars().count()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(…)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_does_not_show_itself() {
        let s = Secret::new("çok gizli".to_owned());
        assert_eq!(format!("{s:?}"), "Secret(…)");
        assert_eq!((s.len(), s.is_empty(), s.reveal()), (9, false, "çok gizli"));
    }
}
