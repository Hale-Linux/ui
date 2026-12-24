//! Several screens show the same page, and nobody knows which one the person looks at.

use hale_ui::{Engine, Event, prelude::*};
use std::cell::Cell;

/// A long text, and whether all of it was seen.
#[derive(Default)]
struct Letter {
    seen: Cell<bool>,
}

impl App for Letter {
    type Msg = ();

    fn view(&self, env: &Env) -> Node<()> {
        let lines = (0..60).map(|i| text(format!("Line {i}")).into());
        self.seen.set(env.read_to_end("letter"));
        scroll("letter", column(lines)).fill()
    }

    fn update(&mut self, (): (), _: &mut Cx<()>) {}
}

fn open(sizes: &[(i32, i32)]) -> Engine<Letter> {
    let mut engine = Engine::new(Letter::default(), Options::default());
    for (w, h) in sizes {
        engine.add_screen(*w, *h, 1.0);
    }
    engine.frame(0.0);
    engine
}

fn press(engine: &mut Engine<Letter>, now: f64, code: Code) {
    engine.input(now, Event::Key(Key::down(code)));
    engine.input(now, Event::Key(Key::up(code)));
    engine.frame(now);
}

const LARGE: (i32, i32) = (1920, 1600);
const SMALL: (i32, i32) = (800, 480);

#[test]
fn a_page_is_read_when_the_smallest_screen_has_shown_its_end() {
    assert!(open(&[LARGE]).app().seen.get(), "everything fits");
    for sizes in [[LARGE, SMALL], [SMALL, LARGE]] {
        let mut engine = open(&sizes);
        assert!(!engine.app().seen.get(), "{sizes:?}: the small one shows only the beginning");
        let mut pages = 0;
        while !engine.app().seen.get() {
            pages += 1;
            assert!(pages < 10, "{sizes:?}: the end cannot be reached");
            press(&mut engine, f64::from(pages) * 1000.0, Code::PageDown);
        }
        assert!(pages > 1, "{sizes:?}: whoever looks at the small one would have missed something");
    }
}
