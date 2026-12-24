use super::*;
use crate::{
    input::{Code, Key},
    node::Node,
    prelude::*,
};

#[derive(Default)]
struct Form {
    name: String,
    held: bool,
    rang: bool,
}

#[derive(Clone)]
enum Msg {
    Name(String),
    Held,
    Rang,
}

impl App for Form {
    type Msg = Msg;

    fn view(&self, _: &Env) -> Node<Msg> {
        col![
            field("name", "Name", &*self.name, Msg::Name).autofocus(),
            action("Hold", Msg::Held).id("hold").hold(2000.0)
        ]
    }

    fn update(&mut self, msg: Msg, _: &mut Cx<Msg>) {
        match msg {
            Msg::Name(name) => self.name = name,
            Msg::Held => self.held = true,
            Msg::Rang => self.rang = true,
        }
    }

    fn key(&mut self, key: &Key, cx: &mut Cx<Msg>) {
        if key.code == Code::Escape && key.press == Press::Down {
            cx.after(1000.0, Msg::Rang);
        }
    }
}

fn open() -> Engine<Form> {
    let mut engine = Engine::new(Form::default(), Options::default());
    engine.add_screen(800, 600, 1.0);
    engine.frame(0.0);
    engine
}

#[test]
fn keys_that_arrive_together_all_count() {
    let mut engine = open();
    for c in "şule".chars() {
        engine.input(5.0, Event::Key(Key::down(Code::Char(c))));
        engine.input(5.0, Event::Key(Key::up(Code::Char(c))));
    }
    assert!(!engine.frame(6.0)[0].is_empty());
    assert_eq!(engine.app().name, "şule");
}

#[test]
fn a_hold_begins_with_the_key_even_after_a_long_rest() {
    let mut engine = open();
    engine.input(60_000.0, Event::Key(Key::down(Code::Tab)));
    engine.frame(60_000.0);
    // Nothing happens for ten minutes, and nothing is drawn.
    engine.input(660_000.0, Event::Key(Key::down(Code::Enter)));
    for ms in [1.0, 1000.0, 1999.0] {
        engine.frame(660_000.0 + ms);
        assert!(!engine.app().held, "after {ms} ms");
    }
    engine.frame(662_001.0);
    assert!(engine.app().held);
}

#[test]
fn a_timer_begins_with_the_key_that_set_it() {
    let mut engine = open();
    engine.input(90_000.0, Event::Key(Key::down(Code::Escape)));
    engine.frame(90_001.0);
    assert!(!engine.app().rang);
    assert!((engine.wake_at() - 91_000.0).abs() < 1.0);
    engine.frame(91_000.0);
    assert!(engine.app().rang);
}
