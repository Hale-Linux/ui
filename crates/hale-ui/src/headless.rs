//! A screen that exists only in memory: for tests and pictures.
//!
//! Time stands still until [`Stage::advance`] is called, so every picture can be made again exactly.

use crate::{
    app::App,
    emit::What,
    engine::{Engine, Options},
    env::Id,
    geom::Px,
    input::{Code, Event, Key, Mods, Press},
    look::Design,
    text::FontFile,
};
use std::{
    fs::File,
    io::{BufReader, BufWriter},
    path::Path,
};

/// Something on a page that a person can reach.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// Its name.
    pub id: Id,
    /// What it is.
    pub kind: Reached,
    /// The part of it that can be seen: left, top, width and height.
    pub seen: [f32; 4],
}

/// See [`Reach`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reached {
    /// A button, a link or a row.
    Press {
        /// Enter presses it when nothing else has the focus.
        main: bool,
        /// How long it has to be held, in milliseconds; usually not at all.
        hold: f32,
    },
    /// A field for text.
    Field,
    /// A list of so many rows, each so high.
    List {
        /// How many.
        rows: usize,
        /// How high.
        high: f32,
    },
    /// Something that is longer than its place.
    Scroll,
}

/// Plays a program without a display.
pub struct Stage<A: App> {
    engine: Engine<A>,
    pixels: Vec<u32>,
    width: i32,
    height: i32,
    scale: f32,
    now: f64,
    /// Pixels drawn by the last frame.
    pub drawn: i64,
}

impl<A: App> Stage<A> {
    /// Opens a program on a screen of `width` by `height` device pixels.
    pub fn new(app: A, width: u32, height: u32, scale: f32, options: Options) -> Self {
        let (width, height) = (width as i32, height as i32);
        let mut engine = Engine::new(app, options);
        engine.add_screen(width, height, scale);
        let pixels = vec![0; (width * height) as usize];
        let mut stage = Self { engine, pixels, width, height, scale, now: 0.0, drawn: 0 };
        stage.settle();
        stage
    }

    /// The program.
    pub fn app(&self) -> &A {
        self.engine.app()
    }

    /// The engine, for everything the stage has no shortcut for.
    pub fn engine(&mut self) -> &mut Engine<A> {
        &mut self.engine
    }

    /// Shows the window in the design of a person: `look` is the text of a `look.json`, `smallest` the
    /// size that the window cannot fall below. A text that is none means Hale's own design. Fonts are not
    /// taken over, so that a picture looks the same on every computer.
    pub fn follow(&mut self, look: &str, smallest: (u32, u32)) {
        let design = Design::read(look);
        let room = (self.width as f32 / self.scale, self.height as f32 / self.scale);
        let zoom = design.as_ref().map_or(1.0, |d| d.zoom(room, (smallest.0 as f32, smallest.1 as f32)));
        self.engine.resize(0, self.width, self.height, self.scale * zoom);
        self.engine.follow(design);
        self.settle();
    }

    /// Sets every text in JetBrains Mono, as a design with that font does. Its letters are wider than those of
    /// Hale's own fonts, and it is part of hale-ui, so that a picture looks the same on every computer.
    pub fn follow_mono(&mut self) {
        let file = |bold: bool| {
            let name = if bold { "JetBrainsMono-Bold.otf" } else { "JetBrainsMono-Regular.otf" };
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts").join(name);
            Some(FontFile { path, index: 0, weight: None })
        };
        self.engine.set_faces(&[false, false, true, true, false, false, true].map(file));
        self.settle();
    }

    /// The exit code, once the program asked to end.
    pub fn ended(&self) -> Option<i32> {
        self.engine.ended()
    }

    fn frame(&mut self) {
        let damage = self.engine.frame(self.now);
        self.drawn = damage[0].area();
        for r in damage[0].rects() {
            let (w, pixels) = (self.width, &mut self.pixels);
            self.engine.paint(0, *r, |y, x, row| {
                let at = (y * w + x) as usize;
                pixels[at..at + row.len()].copy_from_slice(row);
            });
        }
    }

    /// Draws until nothing has to be drawn at this moment.
    pub fn settle(&mut self) {
        for _ in 0..8 {
            self.frame();
            if self.engine.wake_at() > self.now {
                break;
            }
        }
    }

    /// Lets time pass, frame by frame.
    pub fn advance(&mut self, ms: f64) {
        let end = self.now + ms;
        while self.now < end {
            self.now = self.engine.wake_at().max(self.now + 1.0).min(end);
            self.frame();
        }
        self.settle();
    }

    /// Anything a person can do.
    pub fn event(&mut self, event: Event) {
        self.engine.input(self.now, event);
        self.settle();
    }

    /// Presses and releases a key.
    pub fn press(&mut self, code: Code) {
        self.press_with(code, Mods::default());
    }

    /// Presses and releases a key while others are held.
    pub fn press_with(&mut self, code: Code, mods: Mods) {
        self.event(Event::Key(Key::down(code).with(mods)));
        self.event(Event::Key(Key::up(code).with(mods)));
    }

    /// Puts a key down and leaves it there.
    pub fn hold(&mut self, code: Code) {
        self.event(Event::Key(Key::down(code)));
    }

    /// Lets go of a key.
    pub fn release(&mut self, code: Code) {
        self.event(Event::Key(Key { press: Press::Up, ..Key::up(code) }));
    }

    /// Types a text letter by letter.
    pub fn write(&mut self, text: &str) {
        for c in text.chars() {
            self.press(if c == ' ' { Code::Space } else { Code::Char(c) });
        }
    }

    /// Clicks in the middle of a component. False when it is not on the page.
    pub fn click(&mut self, id: impl Into<Id>) -> bool {
        let Some((x, y)) = self.engine.center_of(id.into()) else { return false };
        self.event(Event::Move { screen: 0, x, y });
        self.event(Event::Button(true));
        self.event(Event::Button(false));
        true
    }

    /// Clicks at a point.
    pub fn click_at(&mut self, x: f32, y: f32) {
        self.event(Event::Move { screen: 0, x, y });
        self.event(Event::Button(true));
        self.event(Event::Button(false));
    }

    /// Everything on the page that Tab reaches, in its order: what a person can press, fill in or move.
    pub fn reach(&self) -> Vec<Reach> {
        let regions = self.engine.screens.iter().flat_map(|s| &s.regions).filter(|r| r.stops());
        regions
            .map(|r| {
                let kind = match &r.what {
                    What::Press { main, hold, .. } => Reached::Press { main: *main, hold: *hold },
                    What::Edit { .. } => Reached::Field,
                    What::List { len, row, .. } => Reached::List { rows: *len, high: *row },
                    What::Scroll { .. } => Reached::Scroll,
                };
                Reach { id: r.id, kind, seen: [r.clip.x, r.clip.y, r.clip.w, r.clip.h] }
            })
            .collect()
    }

    /// What has the focus.
    pub fn focus(&self) -> Option<Id> {
        self.engine.env.focus
    }

    /// Whether the component has the focus.
    pub fn focused(&self, id: impl Into<Id>) -> bool {
        self.engine.env.focused(id)
    }

    /// Every text on the page.
    pub fn words(&self) -> &[String] {
        &self.engine.studio.words
    }

    /// The texts with a line that ends inside a word: their room is too narrow for the word. A path may do
    /// that, the name of a button may not.
    pub fn broken(&self) -> &[String] {
        &self.engine.studio.broken
    }

    /// Whether a text can be read somewhere on the page.
    pub fn shows(&self, text: &str) -> bool {
        self.words().iter().any(|w| w.contains(text))
    }

    /// The picture as rows of premultiplied ARGB.
    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    /// The picture as RGBA bytes with straight alpha.
    pub fn rgba(&self) -> Vec<u8> {
        self.pixels
            .iter()
            .flat_map(|p| {
                let [a, r, g, b] = p.to_be_bytes();
                let back = |v: u8| if a == 0 { 0 } else { (u32::from(v) * 255 / u32::from(a)).min(255) as u8 };
                [back(r), back(g), back(b), a]
            })
            .collect()
    }

    /// Draws everything again and compares it with what partial drawing left on the screen.
    pub fn is_consistent(&mut self) -> bool {
        let mut fresh = vec![0; self.pixels.len()];
        let w = self.width;
        self.engine.paint(0, Px::new(0, 0, self.width, self.height), |y, x, row| {
            let at = (y * w + x) as usize;
            fresh[at..at + row.len()].copy_from_slice(row);
        });
        fresh == self.pixels
    }

    /// Writes the picture as a PNG file.
    pub fn save(&self, path: impl AsRef<Path>) -> std::io::Result<()> {
        write(path.as_ref(), self.width as u32, self.height as u32, &self.rgba())
    }

    /// Compares the picture with the one kept under `path`. When they differ, `*.actual.png` and
    /// `*.diff.png` are written beside it and the error says how much is different.
    ///
    /// With `HALE_UI_ACCEPT=1` in the environment the kept picture is replaced instead. It has fewer
    /// shades than the real one, which makes it four times smaller; the comparison knows that.
    pub fn compare(&self, path: impl AsRef<Path>) -> Result<(), String> {
        let (path, now) = (path.as_ref(), self.rgba());
        let (w, h) = (self.width as u32, self.height as u32);
        let failed = |e: std::io::Error| format!("{}: {e}", path.display());
        if std::env::var_os("HALE_UI_ACCEPT").is_some_and(|v| v == "1") {
            let fewer: Vec<u8> = now.iter().map(|v| rounded(*v)).collect();
            return write(path, w, h, &fewer).map_err(failed);
        }
        let kept = read(path).map_err(failed)?;
        let (actual, diff) = (path.with_extension("actual.png"), path.with_extension("diff.png"));
        if (kept.0, kept.1) != (w, h) {
            write(&actual, w, h, &now).map_err(failed)?;
            return Err(format!("{}: {w}x{h} instead of {}x{}", path.display(), kept.0, kept.1));
        }
        let mut marks = vec![0; now.len()];
        let mut count = 0;
        let (now4, kept4) = (now.as_chunks::<4>().0, kept.2.as_chunks::<4>().0);
        for ((mark, a), b) in marks.as_chunks_mut::<4>().0.iter_mut().zip(now4).zip(kept4) {
            let different = a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) > STEP);
            count += usize::from(different);
            let grey = 235 - (255 - a[1]) / 8;
            *mark = if different { [220, 0, 60, 255] } else { [grey, grey, grey, 255] };
        }
        if count == 0 {
            let _ = (std::fs::remove_file(actual), std::fs::remove_file(diff));
            return Ok(());
        }
        write(&actual, w, h, &now).and_then(|()| write(&diff, w, h, &marks)).map_err(failed)?;
        Err(format!("{}: {count} pixels are different, see {}", path.display(), diff.display()))
    }
}

/// Kept pictures have only multiples of this.
const STEP: u8 = 16;

fn rounded(v: u8) -> u8 {
    v.saturating_add(STEP / 2) / STEP * STEP
}

fn write(path: &Path, width: u32, height: u32, rgba: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut shades: Vec<[u8; 4]> = Vec::new();
    let few = rgba.as_chunks::<4>().0.iter().all(|p| {
        if !shades.contains(p) {
            shades.push(*p);
        }
        shades.len() <= 128 && p[3] == 255
    });
    let mut png = png::Encoder::new(BufWriter::new(File::create(path)?), width, height);
    png.set_depth(png::BitDepth::Eight);
    png.set_compression(png::Compression::High);
    let bad = |e: png::EncodingError| std::io::Error::other(e);
    if few {
        let index = |p: &[u8; 4]| shades.iter().position(|s| s == p).unwrap_or_default() as u8;
        let data: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(index).collect();
        png.set_color(png::ColorType::Indexed);
        png.set_palette(shades.iter().flat_map(|s| [s[0], s[1], s[2]]).collect::<Vec<u8>>());
        png.set_filter(png::Filter::NoFilter);
        png.write_header().map_err(bad)?.write_image_data(&data).map_err(bad)
    } else {
        png.set_color(png::ColorType::Rgba);
        png.write_header().map_err(bad)?.write_image_data(rgba).map_err(bad)
    }
}

/// Width, height and RGBA bytes of a PNG file.
fn read(path: &Path) -> std::io::Result<(u32, u32, Vec<u8>)> {
    let bad = |e: png::DecodingError| std::io::Error::other(e);
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path)?));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().map_err(bad)?;
    let size = reader.output_buffer_size().ok_or_else(|| std::io::Error::other("the picture is too large"))?;
    let mut data = vec![0; size];
    let info = reader.next_frame(&mut data).map_err(bad)?;
    if info.color_type != png::ColorType::Rgba {
        return Err(std::io::Error::other("the picture has no colours"));
    }
    data.truncate(info.buffer_size());
    Ok((info.width, info.height, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prelude::*;

    struct Page(f32);

    impl App for Page {
        type Msg = ();

        fn view(&self, _: &Env) -> Node<()> {
            stack([ring(RingState::Waiting).size(60.0).shift(self.0, 0.0)]).fill().back(Ink::Sky)
        }

        fn update(&mut self, (): (), _: &mut Cx<()>) {}
    }

    struct Narrow;

    impl App for Narrow {
        type Msg = ();

        fn view(&self, _: &Env) -> Node<()> {
            column([text("Güncellemeler").width(110.0), text("iki kısa sözcük").width(110.0)]).fill()
        }

        fn update(&mut self, (): (), _: &mut Cx<()>) {}
    }

    #[test]
    fn a_word_that_breaks_in_wide_letters_is_named() {
        let mut stage = Stage::new(Narrow, 300, 200, 1.0, Options::default());
        assert_eq!(stage.broken(), [""; 0]);
        stage.follow_mono();
        assert_eq!(stage.broken(), ["Güncellemeler"]);
    }

    #[test]
    fn a_kept_picture_notices_every_change() {
        let dir = std::env::temp_dir().join(format!("hale-ui-compare-{}", std::process::id()));
        let stage = |x| Stage::new(Page(x), 80, 60, 1.0, Options::default());
        let path = dir.join("ring.png");
        assert!(stage(0.0).compare(&path).is_err(), "there is nothing to compare with yet");
        let fewer: Vec<u8> = stage(0.0).rgba().iter().map(|v| rounded(*v)).collect();
        write(&path, 80, 60, &fewer).unwrap();
        assert_eq!(stage(0.0).compare(&path), Ok(()));
        assert!(stage(0.5).compare(&path).unwrap_err().contains("pixels are different"));
        assert!(dir.join("ring.actual.png").exists() && dir.join("ring.diff.png").exists());
        assert_eq!(stage(0.0).compare(&path), Ok(()));
        assert!(!dir.join("ring.diff.png").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
