//! Waits for Ctrl+Alt+Shift+Esc on a real keyboard, or for a word from the system service, and then opens
//! the approval screen. Runs as `hale-approve.service`.

use hale_approve::keeper::{Keeper, Setup};
use std::process::ExitCode;

const USAGE: &str = "usage: hale-approve [--socket PATH] [--screen PATH] [--note PATH] [--give-back]";

fn main() -> ExitCode {
    let mut setup = Setup::default();
    let mut give_back = false;
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let place = match arg.to_str() {
            Some("--give-back") => {
                give_back = true;
                continue;
            }
            Some("--socket") => &mut setup.socket,
            Some("--screen") => &mut setup.screen,
            Some("--note") => &mut setup.note,
            _ => return usage(),
        };
        match args.next() {
            Some(path) => *place = path.into(),
            None => return usage(),
        }
    }
    if give_back {
        setup.give_back();
        return ExitCode::SUCCESS;
    }
    // Something may be left from a life before this one.
    setup.give_back();
    let Err(e) = Keeper::new(setup).and_then(Keeper::run) else { return ExitCode::SUCCESS };
    eprintln!("hale-approve cannot go on: {e}");
    ExitCode::FAILURE
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
