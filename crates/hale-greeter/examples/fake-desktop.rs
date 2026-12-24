//! Plays the desktop for tests/vm/login.py: takes its time to start, then draws a page of its own in the
//! person's login session until it is killed.

use hale_ui::{
    App, Cx, Env, FILL, Ink, Lang, Mood, Node, Options, Place as _, heading,
    kms::{Setup, Terminal, run},
    space, stack, t,
};
use std::time::Duration;

struct Desktop;

impl App for Desktop {
    type Msg = ();

    fn view(&self, _: &Env) -> Node<()> {
        let words = heading(t("Masaüstü burada", "The desktop is here")).center();
        stack([space().fill().back(Ink::Selection), words.width(FILL).pad_each(0.0, 300.0, 0.0, 0.0)]).fill()
    }

    fn update(&mut self, (): (), _: &mut Cx<()>) {}
}

fn main() {
    let seconds = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(4);
    std::thread::sleep(Duration::from_secs(seconds));
    let setup = Setup { terminal: Terminal::Session, keep_mode: true, ..Setup::default() };
    let options = Options { lang: Lang::Tr, mood: Mood::Night, still: true };
    match run(Desktop, options, setup) {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("the made-up desktop cannot be shown: {e}");
            std::process::exit(1);
        }
    }
}
