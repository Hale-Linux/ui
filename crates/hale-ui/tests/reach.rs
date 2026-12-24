//! What a person can reach on a page, and that nothing stands in its way.

use hale_ui::{
    headless::{Reached, Stage},
    prelude::*,
};

/// A page that scrolls, with a button in it; both have the names that they are given.
struct Page(&'static str, &'static str);

impl App for Page {
    type Msg = i32;

    fn view(&self, _: &Env) -> Node<i32> {
        let list = choice("list", vec![item("One"), item("Two")], None, |i| i as i32);
        let all = col![
            action("Main", 10).id(self.1),
            link("Off", 11).id("off").enabled(false),
            field("field", "Name", "", |_| 12),
            list.height(80.0),
            space().height(900.0),
        ];
        scroll(self.0, all.pad(20.0))
    }

    fn update(&mut self, msg: i32, cx: &mut Cx<i32>) {
        cx.quit(msg);
    }
}

fn open(page: &'static str, button: &'static str) -> Stage<Page> {
    Stage::new(Page(page, button), 500, 400, 1.0, Options::default())
}

#[test]
fn everything_that_can_be_reached_is_told() {
    let mut stage = open("page", "main");
    let all = stage.reach();
    let kinds: Vec<_> = all.iter().map(|r| (r.id, r.kind)).collect();
    let Reached::List { rows: 2, high } = kinds[3].1 else { panic!("{kinds:?}") };
    let press = Reached::Press { main: true, hold: 0.0 };
    let want = [("page", Reached::Scroll), ("main", press), ("field", Reached::Field)];
    assert_eq!(kinds[..3], want.map(|(id, kind)| (id.into(), kind)), "what is off is not among them");
    assert_eq!(kinds.len(), 4);
    let [x, y, ..] = all[3].seen;
    stage.click_at(x + 30.0, y + high * 1.5);
    assert_eq!(stage.ended(), Some(1), "the second row");
    let mut stage = open("page", "main");
    for wanted in ["page", "main", "field", "list"] {
        stage.press(Code::Tab);
        assert_eq!(stage.focus(), Some(wanted.into()));
    }
}

/// A field far down a page that scrolls.
struct Far;

impl App for Far {
    type Msg = String;

    fn view(&self, _: &Env) -> Node<String> {
        scroll("page", col![space().height(900.0), field("far", "Name", "", |s| s)].pad(20.0))
    }

    fn update(&mut self, _: String, _: &mut Cx<String>) {}
}

#[test]
fn a_field_comes_into_view_when_tab_reaches_it() {
    let mut stage = Stage::new(Far, 500, 400, 1.0, Options::default());
    let high = |s: &Stage<Far>| s.reach().iter().find(|r| r.id == "far".into()).unwrap().seen[3];
    assert!(high(&stage) < 1.0, "it is below the end of the window");
    stage.press(Code::Tab);
    stage.press(Code::Tab);
    assert!(stage.focused("far"));
    let seen = high(&stage);
    assert!(seen > 15.0, "nobody types into what cannot be seen, only {seen} of the line is there");
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "a scroll area at")]
fn two_parts_with_one_name_are_found_while_testing() {
    open("trust", "trust");
}
