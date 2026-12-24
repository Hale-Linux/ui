//! A window in the design of a person.

use hale_ui::prelude::*;

const SMALLEST: (u32, u32) = (600, 460);
const VIOLET: &str = r##"{"version":1,"moods":{"night":{"sky":"#242138","base":"#242138","sheet":"#2A2742",
    "panel":"#2E2A48","text":"#E6E1F7","accent":"#CBA6F7","ring":"#F5C2E7"}},"radius":14,"scale":1.25,
    "motion":{"quick":0,"normal":0,"slow":0}}"##;

struct Page;

impl App for Page {
    type Msg = String;

    fn view(&self, _: &Env) -> Node<String> {
        let form = col![
            text("Merhaba"),
            field("name", "Name", "", |s| s).autofocus(),
            space().width(200.0).height(80.0).back(Ink::Accent).radius(hale_ui::tokens::RADIUS),
            action("Continue", String::from("go")).id("go"),
        ];
        stack([space().fill().back(Ink::Sky), form.gap(20.0).pad(40.0)])
    }

    fn update(&mut self, msg: String, cx: &mut Cx<String>) {
        if msg == "go" {
            cx.quit(3);
        }
    }
}

fn open(mood: Mood) -> Stage<Page> {
    Stage::new(Page, 1000, 760, 1.0, Options { mood, ..Options::default() })
}

/// The colour in the corner, which is the sky.
fn corner(stage: &Stage<Page>) -> u32 {
    stage.pixels()[0]
}

#[test]
fn a_design_is_put_on_and_taken_off_again() {
    let mut stage = open(Mood::Night);
    let hale = stage.pixels().to_vec();
    stage.follow(VIOLET, SMALLEST);
    assert_eq!(corner(&stage), 0xFF24_2138);
    assert!(stage.pixels().contains(&0xFFCB_A6F7), "the accent");
    assert!(stage.is_consistent());
    // What is broken, and what is empty, is Hale's own design, to the pixel.
    for text in ["", "{ broken", "{}", "[1]"] {
        stage.follow(VIOLET, SMALLEST);
        stage.follow(text, SMALLEST);
        assert!(stage.pixels() == hale, "{text:?}");
    }
}

#[test]
fn an_approval_never_follows() {
    let mut stage = open(Mood::Approval);
    let hale = stage.pixels().to_vec();
    stage.follow(&VIOLET.replace(r#""scale":1.25,"#, ""), SMALLEST);
    assert!(stage.pixels() == hale);
}

#[test]
fn larger_pages_are_still_hit_where_they_are_drawn() {
    let mut stage = open(Mood::Night);
    stage.follow(VIOLET, SMALLEST);
    assert!(stage.click("go"));
    assert_eq!(stage.ended(), Some(3));
}

#[test]
fn a_design_without_motion_stands_still() {
    let mut stage = open(Mood::Night);
    stage.follow(VIOLET, SMALLEST);
    stage.press(Code::Tab);
    assert!(!stage.engine().moving(), "nothing is on its way");
    stage.follow("{}", SMALLEST);
    stage.press(Code::Tab);
    assert!(stage.engine().moving(), "and Hale's own design moves again");
}
