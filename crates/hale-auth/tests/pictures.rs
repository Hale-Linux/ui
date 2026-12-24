//! Every state of the password window as a picture, in both languages.

mod common;

use common::*;
use hale_auth::{
    asker::Asker,
    askpass::{self, Wish},
    helper::Heard,
    order::Order,
    window::Window,
};
use hale_ui::{Code, Event, Lang, Mood, Options, headless::Stage, same, t};
use std::path::{Path, PathBuf};

fn unit() -> Order {
    let mut o = order("org.freedesktop.systemd1.manage-units");
    o.message = "Authentication is required to restart 'cups.service'.".into();
    o.details = vec![("unit".into(), "cups.service".into()), ("verb".into(), "restart".into())];
    o
}

fn app(name: hale_ui::Words, command: &str) -> Asker {
    Asker { name, within: None, command: command.into(), pid: 2154 }
}

type Make = fn(Lang, Mood, Size) -> Prompt;
/// Name of a state and how to get there.
type State = (&'static str, Make);

fn usual(lang: Lang, mood: Mood, size: Size) -> Prompt {
    let me = vec![person("deniz", "Deniz Kaya", true)];
    let mut p = Prompt::colored(lang, mood, size, unit(), me, Some(systemctl()), true);
    p.asks("Password: ");
    p
}

fn other(lang: Lang, mood: Mood, size: Size, order: Order, asker: Asker) -> Prompt {
    let me = vec![person("deniz", "Deniz Kaya", true)];
    let mut p = Prompt::colored(lang, mood, size, order, me, Some(asker), true);
    p.asks("Password: ");
    p.stage.advance(300.0);
    p
}

const STATES: &[State] = &[
    ("01-ask", |l, m, s| {
        let mut p = usual(l, m, s);
        p.stage.advance(300.0);
        p
    }),
    ("02-typed", |l, m, s| {
        let mut p = usual(l, m, s);
        p.stage.write("gizlişifre");
        p.stage.advance(300.0);
        p
    }),
    ("03-shown", |l, m, s| {
        let mut p = usual(l, m, s);
        p.stage.write("çok gizli şifre");
        p.stage.click("show");
        p.stage.advance(300.0);
        p
    }),
    ("04-checking", |l, m, s| {
        let mut p = usual(l, m, s);
        p.stage.write("gizli");
        p.stage.press(Code::Enter);
        p.stage.advance(500.0);
        p
    }),
    ("05-wrong", |l, m, s| {
        let mut p = usual(l, m, s);
        p.stage.write("gizli");
        p.stage.press(Code::Enter);
        p.hear(Heard::Over(false));
        p.asks("Password: ");
        p.stage.advance(300.0);
        p
    }),
    ("06-details", |l, m, s| {
        let mut p = usual(l, m, s);
        p.stage.click("details");
        p.stage.advance(400.0);
        p
    }),
    ("07-app", |l, m, s| {
        let mut o = order("org.freedesktop.Flatpak.app-install");
        o.details = vec![("ref".into(), "app/org.gimp.GIMP/x86_64/stable".into()), ("origin".into(), "flathub".into())];
        other(l, m, s, o, app(t("Keşfet", "Discover"), "/usr/bin/plasma-discover"))
    }),
    ("08-network", |l, m, s| {
        let o = order("org.freedesktop.NetworkManager.settings.modify.system");
        other(l, m, s, o, app(t("Sistem Ayarları", "System Settings"), "/usr/bin/systemsettings"))
    }),
    ("09-command", |l, m, s| {
        let mut o = order("org.freedesktop.policykit.exec");
        o.message = "Authentication is needed to run `/usr/bin/dnf' as the super user".into();
        o.details = vec![
            ("program".into(), "/usr/bin/dnf".into()),
            ("command_line".into(), "/usr/bin/dnf install htop".into()),
            ("user".into(), "root".into()),
        ];
        let command = "pkexec dnf install htop".into();
        other(l, m, s, o, Asker { name: same("pkexec"), within: Some(same("Alacritty")), command, pid: 311 })
    }),
    ("10-admin", |l, m, s| {
        let mut p = Prompt::colored(l, m, s, unit(), admins(), Some(systemctl()), true);
        p.asks("Password: ");
        p.stage.advance(300.0);
        p
    }),
    ("11-more", |l, m, s| {
        let mut p = usual(l, m, s);
        p.waiting(2);
        p
    }),
    ("12-code", |l, m, s| {
        let mut p = usual(l, m, s);
        p.stage.write("gizli");
        p.stage.press(Code::Enter);
        p.hear(Heard::Asks { words: "Verification code: ".into(), visible: true });
        p.stage.write("493 027");
        p.stage.advance(300.0);
        p
    }),
    ("13-caps", |l, m, s| {
        let mut p = usual(l, m, s);
        p.stage.event(Event::Caps(true));
        p.stage.write("GIZ");
        p.stage.advance(300.0);
        p
    }),
    ("18-caps-wrong", |l, m, s| {
        let mut p = usual(l, m, s);
        p.stage.event(Event::Caps(true));
        p.stage.write("GIZLI");
        p.stage.press(Code::Enter);
        p.hear(Heard::Over(false));
        p.stage.advance(300.0);
        p
    }),
    ("14-no-keyboard", |l, m, s| {
        let mut p = usual(l, m, s);
        p.stage.event(Event::Keyboard(false));
        p.stage.advance(300.0);
        p
    }),
    ("15-no-helper", |l, m, s| {
        let me = vec![person("deniz", "Deniz Kaya", true)];
        Prompt::colored(l, m, s, unit(), me, Some(systemctl()), false)
    }),
    ("16-unknown", |l, m, s| {
        let mut o = order("com.example.vpn.configure-the-tunnel");
        o.message = "The VPN service of the example company wants to configure the tunnel, change the routes of all \
                     connections and restart the network services of this computer, for which it needs the password of an administrator"
            .into();
        let command = "/opt/example/vpn/bin/example-vpn-service --configure --all-connections --restart --log=/var/log/example/vpn.log".into();
        let mut p = other(l, m, s, o, Asker { name: same("example-vpn-service"), within: None, command, pid: 99_412 });
        p.stage.click("details");
        p.stage.advance(400.0);
        p
    }),
    ("17-finger", |l, m, s| {
        let mut p = usual(l, m, s);
        p.hear(Heard::Tells { words: "Place your finger on the fingerprint reader".into(), bad: false });
        p.stage.advance(300.0);
        p
    }),
];

/// What `sudo -A` and `ssh` ask: name, question, wish, the command that asks.
const QUESTIONS: &[(&str, &str, Wish, &str)] = &[
    ("20-sudo", "[sudo] password for deniz: ", Wish::Answer, "sudo -A systemctl restart cups"),
    ("21-ssh-key", "Enter passphrase for key '/home/deniz/.ssh/id_ed25519': ", Wish::Answer, "ssh depo"),
    ("22-ssh-password", "deniz@example.org's password: ", Wish::Answer, "ssh deniz@example.org"),
    (
        "23-ssh-host",
        "The authenticity of host 'depo (10.0.0.7)' can't be established.\nED25519 key fingerprint is \
         SHA256:uNiVztksCsDhcc0u9e8BrMUXVD41uW1Qx9Rk0nQVvJk.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ",
        Wish::Answer,
        "ssh depo",
    ),
    (
        "24-ssh-yes",
        "Allow use of key deniz@masa?\nKey fingerprint SHA256:uNiVztksCsDhcc0u9e8BrMUXVD41uW1Qx9Rk0nQVvJk.",
        Wish::Consent,
        "ssh-agent -D",
    ),
    ("25-ssh-touch", "Confirm user presence for key ED25519-SK deniz@masa", Wish::Notice, "ssh depo"),
];

/// A folder for looking at pictures: `make pictures` sets it.
fn out() -> Option<PathBuf> {
    std::env::var_os("HALE_UI_OUT").map(|d| PathBuf::from(d).join("auth"))
}

fn check(stage: &mut Stage<Window>, name: &str, lang: Lang, mood: Mood, size: Size) -> Option<String> {
    assert!(stage.is_consistent(), "{name} leaves something behind");
    let day = if mood == Mood::Day { "-day" } else { "" };
    let name = format!("{name}-{}-{}{day}.png", size.0, lang.code());
    if let Some(out) = out() {
        stage.save(out.join(&name)).unwrap();
    }
    stage.compare(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pictures").join(name)).err()
}

fn all(names: &[&str], lang: Lang, mood: Mood, size: Size) {
    let wanted = |name: &str| names.is_empty() || names.iter().any(|n| name.starts_with(n));
    let mut wrong = Vec::new();
    for (name, make) in STATES.iter().filter(|s| wanted(s.0)) {
        wrong.extend(check(&mut make(lang, mood, size).stage, name, lang, mood, size));
    }
    for (name, prompt, wish, command) in QUESTIONS.iter().filter(|q| wanted(q.0)) {
        let program = command.split(' ').next().unwrap_or_default();
        let asker = Asker { name: same(program), within: Some(same("Alacritty")), command: (*command).into(), pid: 77 };
        let window = askpass::window(prompt, *wish, Some(&asker), |_, _| {});
        let mut stage = Stage::new(window, size.0, size.1, size.2, Options { lang, mood, still: false });
        stage.advance(600.0);
        wrong.extend(check(&mut stage, name, lang, mood, size));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const LAPTOP: Size = (1366, 768, 1.0);

#[test]
fn every_state_looks_as_it_should_in_turkish() {
    all(&[], Lang::Tr, Mood::Night, LAPTOP);
}

#[test]
fn every_state_looks_as_it_should_in_english() {
    all(&[], Lang::En, Mood::Night, LAPTOP);
}

#[test]
fn it_looks_as_it_should_by_day() {
    all(&["01", "05", "18", "20"], Lang::Tr, Mood::Day, LAPTOP);
}

#[test]
fn it_looks_as_it_should_on_other_screens() {
    all(&["01", "05", "16", "23"], Lang::Tr, Mood::Night, (1024, 768, 1.0));
    all(&["02"], Lang::Tr, Mood::Night, (1920, 1080, 1.0));
    all(&["01"], Lang::Tr, Mood::Night, (800, 600, 1.0));
    all(&["01"], Lang::En, Mood::Night, (3840, 2160, 2.0));
}

/// Draws every state at the sizes that people have, only for looking at them.
#[test]
fn all_of_them_for_looking() {
    if out().is_none() || std::env::var_os("HALE_UI_ALL").is_none() {
        return;
    }
    for lang in [Lang::Tr, Lang::En] {
        for size in [(1024, 768, 1.0), (1920, 1080, 1.0), (3840, 2160, 2.0)] {
            for (name, make) in STATES {
                make(lang, Mood::Night, size)
                    .stage
                    .save(out().unwrap().join(format!("{name}-{}-{}.png", size.0, lang.code())))
                    .unwrap();
            }
        }
    }
}
