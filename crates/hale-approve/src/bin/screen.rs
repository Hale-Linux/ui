//! The approval screen itself. `hale-approve` starts it and watches over it.

use hale_approve::{flow::Flow, rival, system::System, wire::SOCKET};
use hale_ui::{
    Lang, Mood, Options,
    kms::{self, Setup, Terminal},
};
use std::{path::PathBuf, process::ExitCode, time::Duration};

fn main() -> ExitCode {
    guard();
    let (mut socket, mut back_to) = (PathBuf::from(SOCKET), None);
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match (arg.to_str(), args.next()) {
            (Some("--socket"), Some(path)) => socket = path.into(),
            (Some("--back"), Some(terminal)) => back_to = terminal.to_str().and_then(|n| n.parse().ok()),
            _ => {
                eprintln!("usage: hale-approve-screen [--socket PATH] [--back TERMINAL]");
                return ExitCode::from(2);
            }
        }
    }
    let (layout, variant) = keyboard(&std::fs::read_to_string("/etc/vconsole.conf").unwrap_or_default());
    let setup = Setup {
        terminal: Terminal::New,
        layout,
        variant,
        pointer: false,
        grab: true,
        physical_only: true,
        keep_mode: true,
        end_when_left: true,
        switch_keys: false,
        // Otherwise a program could take the screen away before anybody has read it, again and again.
        stay_in_front: true,
        back_to,
        evict: Some(rival::end),
        patience: Some(Duration::from_secs(5)),
        ..Setup::default()
    };
    let options = Options { lang: Lang::of_system(), mood: Mood::Approval, still: false };
    match kms::run(Flow::new(System::new(socket)), options, setup) {
        // Somebody went to another terminal, or the service is stopped: both are orderly.
        Ok(0 | kms::LEFT | kms::STOPPED) => ExitCode::SUCCESS,
        Ok(code) => ExitCode::from(code as u8),
        Err(e) => {
            eprintln!("the approval screen cannot be shown: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Never outlives the program that watches over us, and never leaves a password in a memory dump.
fn guard() {
    // SAFETY: both calls take plain numbers and change nothing but this process.
    unsafe {
        libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
    }
}

/// The keyboard layout of the system: what xkb is told, or else the name of the console's own map.
fn keyboard(conf: &str) -> (String, String) {
    let value = |key: &str| {
        conf.lines()
            .filter_map(|l| l.trim().strip_prefix(key)?.strip_prefix('='))
            .map(|v| v.trim_matches(['"', '\'']).to_owned())
            .rfind(|v| !v.is_empty())
    };
    if let Some(layout) = value("XKBLAYOUT") {
        return (layout, value("XKBVARIANT").unwrap_or_default());
    }
    match value("KEYMAP").as_deref() {
        None => ("tr".into(), String::new()),
        Some("trf" | "tr_f-latin5") => ("tr".into(), "f".into()),
        Some(map) => (map.split(['-', '_']).next().unwrap_or_default().get(..2).unwrap_or("tr").into(), String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_layout_of_the_system_is_used() {
        let is = |conf: &str, layout: &str, variant: &str| {
            assert_eq!(keyboard(conf), (layout.to_owned(), variant.to_owned()), "{conf}");
        };
        is("XKBLAYOUT=\"tr\"\nXKBVARIANT=f\nKEYMAP=trf\n", "tr", "f");
        is("KEYMAP=trq\n", "tr", "");
        is("KEYMAP=\"trf\"", "tr", "f");
        is("KEYMAP=us-acentos", "us", "");
        is("# nothing\nXKBLAYOUT=\n", "tr", "");
        is("XKBLAYOUT=de,us\nXKBVARIANT=nodeadkeys,\n", "de,us", "nodeadkeys,");
    }
}
