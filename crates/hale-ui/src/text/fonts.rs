//! The seven faces every Hale screen uses are part of the program, so a screen looks the same in a
//! picture made by a test, in the initramfs and on the desktop. Letters they do not hold (Arabic,
//! Cyrillic, Chinese …) come from the fonts of the system, opened only when such a letter shows up.

use std::{fs::File, path::PathBuf, rc::Rc};
use swash::{CacheKey, FontRef};

/// The faces a text can use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Face {
    /// Inter 400, running text.
    #[default]
    Text,
    /// Inter 500, links and names.
    Medium,
    /// Inter 600, emphasis.
    Strong,
    /// Schibsted Grotesk 600, headings up to 60.
    Heading,
    /// Schibsted Grotesk 500, headings above 60.
    Display,
    /// JetBrains Mono 400, code and paths.
    Mono,
    /// JetBrains Mono 700.
    MonoBold,
}

const EMBEDDED: [&[u8]; 7] = [
    include_bytes!("../../fonts/Inter-Regular.ttf"),
    include_bytes!("../../fonts/Inter-Medium.ttf"),
    include_bytes!("../../fonts/Inter-SemiBold.ttf"),
    include_bytes!("../../fonts/SchibstedGrotesk-SemiBold.ttf"),
    include_bytes!("../../fonts/SchibstedGrotesk-Medium.ttf"),
    include_bytes!("../../fonts/JetBrainsMono-Regular.otf"),
    include_bytes!("../../fonts/JetBrainsMono-Bold.otf"),
];

/// Where other letters are looked for, best first. A name may be a file or a folder.
const SYSTEM: [&str; 7] = [
    "/usr/share/fonts/rsms-inter-fonts/Inter-Regular.ttf",
    "/usr/share/fonts/google-noto-vf",
    "/usr/share/fonts/google-noto",
    "/usr/share/fonts/google-noto-sans-cjk-vf-fonts",
    "/usr/share/fonts/google-droid-sans-fonts",
    "/usr/share/fonts/truetype/noto",
    "/usr/share/fonts/truetype/dejavu",
];

enum Data {
    Static(&'static [u8]),
    Mapped(Rc<Map>),
}

impl Data {
    fn bytes(&self) -> &[u8] {
        match self {
            Data::Static(b) => b,
            Data::Mapped(m) => m.bytes(),
        }
    }
}

struct Font {
    data: Data,
    offset: u32,
    key: CacheKey,
}

/// All fonts opened so far; a font is named by its position.
pub(crate) struct Fonts {
    open: Vec<Font>,
    system: Option<Vec<PathBuf>>,
    missing: Vec<char>,
}

impl Fonts {
    pub fn new() -> Self {
        let open = EMBEDDED
            .iter()
            .map(|b| {
                let f = FontRef::from_index(b, 0).expect("the embedded fonts are valid");
                Font { data: Data::Static(b), offset: f.offset, key: f.key }
            })
            .collect();
        Self { open, system: None, missing: Vec::new() }
    }

    pub fn get(&self, font: u16) -> FontRef<'_> {
        let f = &self.open[usize::from(font)];
        FontRef { data: f.data.bytes(), offset: f.offset, key: f.key }
    }

    /// The font that can draw `c` when `face` is wanted.
    pub fn font_for(&mut self, face: Face, c: char) -> u16 {
        let first = face as u16;
        if c.is_whitespace() || self.get(first).charmap().map(c) != 0 {
            return first;
        }
        if self.missing.contains(&c) {
            return first;
        }
        for i in 0..self.open.len() as u16 {
            if self.get(i).charmap().map(c) != 0 {
                return i;
            }
        }
        let found = self.search(c);
        if found.is_none() && self.missing.len() < 256 {
            self.missing.push(c);
        }
        found.unwrap_or(first)
    }

    fn search(&mut self, c: char) -> Option<u16> {
        let files = self.system.get_or_insert_with(system_fonts);
        for path in files.iter() {
            let Some(map) = Map::open(path) else { continue };
            let Some(f) = FontRef::from_index(map.bytes(), 0) else { continue };
            if f.charmap().map(c) == 0 {
                continue;
            }
            let (offset, key) = (f.offset, f.key);
            self.open.push(Font { data: Data::Mapped(Rc::new(map)), offset, key });
            return Some(self.open.len() as u16 - 1);
        }
        None
    }
}

fn system_fonts() -> Vec<PathBuf> {
    let mut all = Vec::new();
    for place in SYSTEM {
        let path = PathBuf::from(place);
        if path.is_file() {
            all.push(path);
        } else if let Ok(dir) = std::fs::read_dir(&path) {
            let mut files: Vec<PathBuf> = dir
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
                    let known = [".ttf", ".otf", ".ttc"].iter().any(|e| name.ends_with(e));
                    known && !name.contains("Italic") && !name.contains("Emoji") && name.contains("Sans")
                })
                .collect();
            files.sort_by_key(|p| (p.as_os_str().len(), p.clone()));
            all.append(&mut files);
        }
    }
    all
}

/// A font file mapped into memory: only the pages that are looked at take up space.
struct Map {
    at: *mut std::ffi::c_void,
    len: usize,
}

impl Map {
    fn open(path: &std::path::Path) -> Option<Self> {
        use rustix::mm::{MapFlags, ProtFlags, mmap};
        let file = File::open(path).ok()?;
        let len = usize::try_from(file.metadata().ok()?.len()).ok().filter(|l| *l > 12)?;
        // SAFETY: a fresh private read-only mapping that nothing else refers to.
        let at = unsafe { mmap(std::ptr::null_mut(), len, ProtFlags::READ, MapFlags::PRIVATE, &file, 0) }.ok()?;
        Some(Self { at, len })
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: the mapping lives as long as `self` and font files are replaced, never rewritten.
        unsafe { std::slice::from_raw_parts(self.at.cast(), self.len) }
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        // SAFETY: `at` and `len` come from `mmap` and are unmapped once.
        let _ = unsafe { rustix::mm::munmap(self.at, self.len) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_face_holds_turkish_and_the_signs_we_use() {
        let fonts = Fonts::new();
        for face in 0..EMBEDDED.len() as u16 {
            for c in "abcçdefgğhıijklmnoöprsştuüvyzABCÇDEFGĞHIİJKLMNOÖPRSŞTUÜVYZâîûÂÎÛqwxQWX0123456789\
                      .,:;!?…'’‘\"“”()[]{}<>/\\|@#%&*+-–—_=~^°€$£ "
                .chars()
            {
                assert_ne!(fonts.get(face).charmap().map(c), 0, "face {face} has no {c:?}");
            }
        }
    }

    #[test]
    fn unknown_letters_are_remembered_and_do_not_fail() {
        let mut fonts = Fonts::new();
        assert_eq!(fonts.font_for(Face::Mono, '\u{10FFFD}'), Face::Mono as u16);
        assert_eq!(fonts.missing, ['\u{10FFFD}']);
    }
}
