//! A screen that exists only in memory: for tests and pictures.
//!
//! Time stands still until [`Stage::advance`] is called, so every picture can be made again exactly.

use crate::{
    app::App,
    engine::{Engine, Options},
    env::Id,
    geom::Px,
    input::{Code, Event, Key, Mods, Press},
};
use std::{fs::File, io::BufWriter, path::Path};

/// Plays a program without a display.
pub struct Stage<A: App> {
    engine: Engine<A>,
    pixels: Vec<u32>,
    width: i32,
    height: i32,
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
        let mut stage = Self { engine, pixels, width, height, now: 0.0, drawn: 0 };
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

    /// Whether the component has the focus.
    pub fn focused(&self, id: impl Into<Id>) -> bool {
        self.engine.env.focused(id)
    }

    /// Every text on the page.
    pub fn words(&self) -> &[String] {
        &self.engine.studio.words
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
        if let Some(dir) = path.as_ref().parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut png = png::Encoder::new(BufWriter::new(File::create(path)?), self.width as u32, self.height as u32);
        png.set_color(png::ColorType::Rgba);
        png.set_depth(png::BitDepth::Eight);
        let bad = |e: png::EncodingError| std::io::Error::other(e);
        png.write_header().map_err(bad)?.write_image_data(&self.rgba()).map_err(bad)
    }
}
