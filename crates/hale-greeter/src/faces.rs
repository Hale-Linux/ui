//! The pictures of the people, as they stand inside the ring.

use hale_ui::{Picture, Portrait};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// What is known about the pictures of the people.
#[derive(Default)]
pub(crate) struct Faces {
    /// By the name of the account. `None`: there is none, or nobody answered yet.
    known: HashMap<String, Option<Portrait>>,
    /// The one drawn last, for this account at this size.
    drawn: RefCell<Option<(String, u32, Rc<Picture>)>>,
}

impl Faces {
    /// Whether nobody looked for the picture of this account yet; from now on somebody does.
    pub fn is_new(&mut self, login: &str) -> bool {
        let new = !self.known.contains_key(login);
        if new {
            self.known.insert(login.to_owned(), None);
        }
        new
    }

    pub fn found(&mut self, login: String, face: Option<Portrait>) {
        self.known.insert(login, face);
    }

    /// The picture of this account as a circle of so many pixels.
    pub fn round(&self, login: &str, size: u32) -> Option<Rc<Picture>> {
        let face = self.known.get(login)?.as_ref()?;
        let mut drawn = self.drawn.borrow_mut();
        if let Some((_, _, picture)) = drawn.as_ref().filter(|d| d.0 == login && d.1 == size) {
            return Some(Rc::clone(picture));
        }
        let picture = Rc::new(face.round(size)?);
        *drawn = Some((login.to_owned(), size, Rc::clone(&picture)));
        Some(picture)
    }
}
