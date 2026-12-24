use crate::{
    env::{Env, Id},
    lang::{Words, t},
    make::{column, row, space, stack},
    node::{Align, EditSpec, FILL, InputFn, Justify, Kind, Node, Value},
    parts::{link, press::icon, text},
    raster::Icon,
    secret::Secret,
    tokens::{Ink, LINE_FOCUS, LINE_REST, MOTION_QUICK},
};
use std::rc::Rc;

/// A line to write on.
pub struct Field<M> {
    id: Id,
    label: Words,
    placeholder: Words,
    hint: Words,
    error: Words,
    value: Value,
    on_input: InputFn<M>,
    on_submit: Option<M>,
    reveal: Option<M>,
    limit: usize,
    size: f32,
    bare: bool,
    rests: bool,
}

/// A text field on a line. `on_input` gets the whole new text after every change.
pub fn field<M>(
    id: impl Into<Id>,
    label: impl Into<Words>,
    value: impl Into<String>,
    on_input: impl Fn(String) -> M + 'static,
) -> Field<M> {
    Field::new(id.into(), label.into(), Value::Plain(value.into()), InputFn::Plain(Rc::new(on_input)))
}

/// The sign that Caps Lock is on, and nothing while it is off. [`password`] shows it by itself; a page that
/// draws a [`bare`](Field::bare) one puts this beside it. A refused password stays a riddle without it, so it
/// belongs where a message about that does not push it away. [`Env::caps`] has the plain answer.
pub fn caps_lock<M>(env: &Env) -> Option<Node<M>> {
    let words = || text(t("Caps Lock açık", "Caps Lock is on")).size(14.0).lines(1).ink(Ink::Orange);
    env.caps.then(|| row([icon(Icon::Caps, 18.0, 1.5, Ink::Orange), words().into()]).gap(6.0))
}

/// A password field. It shows dots, says when Caps Lock is on and which keyboard layout is in use.
pub fn password<M>(
    id: impl Into<Id>,
    label: impl Into<Words>,
    value: &Secret,
    on_input: impl Fn(Secret) -> M + 'static,
) -> Field<M> {
    Field::new(id.into(), label.into(), Value::Hidden(value.clone(), false), InputFn::Hidden(Rc::new(on_input)))
}

impl<M> Field<M> {
    fn new(id: Id, label: Words, value: Value, on_input: InputFn<M>) -> Self {
        let none = Words::default;
        let (placeholder, hint, error) = (none(), none(), none());
        Self {
            id,
            label,
            placeholder,
            hint,
            error,
            value,
            on_input,
            on_submit: None,
            reveal: None,
            limit: 256,
            size: 18.0,
            bare: false,
            rests: false,
        }
    }

    /// Shown while nothing is written.
    pub fn placeholder(mut self, words: impl Into<Words>) -> Self {
        self.placeholder = words.into();
        self
    }

    /// A quiet explanation under the line.
    pub fn hint(mut self, words: impl Into<Words>) -> Self {
        self.hint = words.into();
        self
    }

    /// What is wrong with the text; the line turns red. Empty words mean that nothing is wrong.
    pub fn error(mut self, words: impl Into<Words>) -> Self {
        self.error = words.into();
        self
    }

    /// Sent when Enter is pressed. Without it, Enter presses the page's main action.
    pub fn on_submit(mut self, msg: M) -> Self {
        self.on_submit = Some(msg);
        self
    }

    /// For passwords: whether the text is shown, and the message that switches it.
    pub fn reveal(mut self, shown: bool, toggle: M) -> Self {
        if let Value::Hidden(_, s) = &mut self.value {
            *s = shown;
            self.reveal = Some(toggle);
        }
        self
    }

    /// The largest number of letters.
    pub fn limit(mut self, letters: usize) -> Self {
        self.limit = letters;
        self
    }

    /// Only what is written, without label, line and messages: for a page that draws its own line and says
    /// the rest itself.
    pub fn bare(mut self) -> Self {
        self.bare = true;
        self
    }

    /// Hides the caret while nobody is asked to write, because the program is busy with the last answer. What is
    /// typed still counts.
    pub fn resting(mut self, rests: bool) -> Self {
        self.rests = rests;
        self
    }

    /// The size of the text: 18, or 22 for a page that is about this one field.
    pub fn size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }
}

impl<M: Clone + 'static> From<Field<M>> for Node<M> {
    fn from(f: Field<M>) -> Self {
        let id = f.id;
        crate::part(move |look| {
            let env = look.env;
            let focused = env.focus == Some(id);
            let wrong = !f.error.is_empty();
            let hidden = matches!(f.value, Value::Hidden(..));
            let shown = matches!(f.value, Value::Hidden(_, true));
            let weight = env.ease(id.child(1), LINE_REST, if focused { LINE_FOCUS } else { LINE_REST }, MOTION_QUICK);
            let ink = if wrong {
                Ink::Red
            } else if focused {
                Ink::Accent
            } else {
                Ink::Border
            };

            let edit = Node::new(Kind::Edit(EditSpec {
                value: f.value,
                placeholder: f.placeholder,
                size: f.size,
                limit: f.limit,
                on_input: f.on_input,
                on_submit: f.on_submit,
                rests: f.rests,
            }))
            .id(id)
            .width(FILL);
            if f.bare {
                return edit;
            }
            let mut line = vec![edit];
            if hidden && focused && !env.layout.is_empty() {
                line.push(text(env.layout.clone()).size(14.0).ink(Ink::Text3).into());
            }
            if let Some(toggle) = f.reveal {
                let words = if shown { t("Gizle", "Hide") } else { t("Göster", "Show") };
                line.push(link(words, toggle).id(id.child(2)).size(15.0).into());
            }

            let below: Node<M> = if wrong {
                text(f.error).size(14.0).ink(Ink::Red).into()
            } else {
                text(f.hint).size(14.0).ink(Ink::Text3).into()
            };
            let label = text(f.label).size(14.0).medium().ink(if focused { Ink::Text } else { Ink::Text2 });
            // Above the line, because the place below it belongs to what is wrong with the password.
            let mut head = vec![label.into()];
            if hidden && focused {
                head.extend(caps_lock(env));
            }
            let bar = space().width(FILL).height(weight).back(ink).at(Align::Start, Align::End);
            column([
                row(head).justify(Justify::Between).width(FILL),
                stack([row(line).gap(16.0).width(FILL).pad_each(0.0, 6.0, 0.0, 9.0 + LINE_FOCUS), bar]).width(FILL),
                below.width(FILL).min_height(21.0).pad_each(0.0, 6.0, 0.0, 0.0),
            ])
            .width(FILL)
        })
    }
}
