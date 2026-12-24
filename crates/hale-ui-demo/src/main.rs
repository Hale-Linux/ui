//! Shows the gallery on the display itself, in a window, or in a picture.

use hale_ui::{
    Lang, Mood, Options,
    headless::Stage,
    kms,
    wayland::{self, Surface},
};
use hale_ui_demo::{Gallery, PAGES};
use std::{process::ExitCode, time::Duration};

const HELP: &str = "\
hale-ui-demo [kms | window | overlay | png FILE]
    kms                 straight on the display, as root (the default)
    window              on a Wayland desktop
    overlay             a question for the password above the desktop
    png FILE            into a picture
Options:
    --page N            1 to 5
    --lang tr|en        --mood night|day|approval        --still
    --size WxH --scale S                                 for png
    --terminal new|none|N   --layout NAME   --grab   --no-pointer    for kms
    --sleep SECONDS     switch the monitors off after so long without a touch
    --stay SECONDS      leave the last picture standing for so long after the end
Keys: F1 F2 page, F3 colours, F4 language, F5 motion, Esc ends";

struct Wanted {
    way: String,
    file: String,
    page: usize,
    runs: bool,
    size: (u32, u32),
    scale: f32,
    options: Options,
    setup: kms::Setup,
    stay: Option<Duration>,
}

fn read(mut args: impl Iterator<Item = String>) -> Result<Wanted, String> {
    let options = Options { lang: Lang::detect(), ..Options::default() };
    let (mut way, mut file, mut page, mut size, mut scale) = ("kms".to_owned(), String::new(), 0, (1920, 1080), 1.0);
    let (mut options, mut setup, mut stay) = (options, kms::Setup::default(), None);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        let bad = |what: &str| format!("{what} is not a value for {arg}");
        match arg.as_str() {
            "kms" | "window" | "overlay" => way = arg,
            "png" => (way, file) = (arg.clone(), value()?),
            "--page" => {
                let v = value()?;
                page = v.parse().ok().filter(|p| (1..=PAGES).contains(p)).ok_or_else(|| bad(&v))? - 1;
            }
            "--lang" => options.lang = Lang::from_locale(&value()?),
            "--mood" => {
                options.mood = match value()?.as_str() {
                    "night" => Mood::Night,
                    "day" => Mood::Day,
                    "approval" => Mood::Approval,
                    other => return Err(bad(other)),
                }
            }
            "--still" => options.still = true,
            "--size" => {
                let v = value()?;
                let parsed = v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)));
                size =
                    parsed.filter(|(w, h)| (1..=8192).contains(w) && (1..=8192).contains(h)).ok_or_else(|| bad(&v))?;
            }
            "--scale" => {
                let v = value()?;
                scale = v.parse().ok().filter(|s| (0.5..=4.0).contains(s)).ok_or_else(|| bad(&v))?;
                setup.scale = Some(scale);
            }
            "--terminal" => {
                let v = value()?;
                setup.terminal = match v.as_str() {
                    "new" => kms::Terminal::New,
                    "none" => kms::Terminal::None,
                    n => kms::Terminal::Number(n.parse().map_err(|_| bad(&v))?),
                };
            }
            "--layout" => setup.layout = value()?,
            "--grab" => setup.grab = true,
            "--no-pointer" => setup.pointer = false,
            "--sleep" | "--stay" => {
                let v = value()?;
                let time = Some(Duration::from_secs(v.parse().map_err(|_| bad(&v))?));
                *(if arg == "--sleep" { &mut setup.sleep_after } else { &mut stay }) = time;
            }
            _ => return Err(format!("{arg} is unknown\n{HELP}")),
        }
    }
    Ok(Wanted { way, file, page, runs: true, size, scale, options, setup, stay })
}

fn show(w: Wanted) -> std::io::Result<i32> {
    match w.way.as_str() {
        "png" => {
            let mut stage = Stage::new(Gallery::new(w.page, false), w.size.0, w.size.1, w.scale, w.options);
            stage.advance(700.0);
            stage.save(&w.file).map(|()| 0)
        }
        "kms" if w.stay.is_some() => {
            let (code, picture) = kms::run_and_stay(Gallery::new(w.page, w.runs), w.options, w.setup)?;
            std::thread::sleep(w.stay.unwrap_or_default());
            drop(picture);
            Ok(code)
        }
        "kms" => kms::run(Gallery::new(w.page, w.runs), w.options, w.setup),
        "overlay" => wayland::run(Gallery::prompt(), w.options, Surface::Overlay { name: "hale-ui-demo".to_owned() }),
        _ => {
            let window = Surface::Window {
                title: "Hale".to_owned(),
                app_id: "hale-ui-demo".to_owned(),
                size: (1366, 768),
                smallest: (960, 640),
            };
            wayland::run(Gallery::new(w.page, w.runs), w.options, window)
        }
    }
}

fn main() -> ExitCode {
    if std::env::args().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    match read(std::env::args().skip(1)).map(show) {
        Ok(Ok(code)) => ExitCode::from(code as u8),
        Ok(Err(e)) => {
            eprintln!("hale-ui-demo: {e}");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
