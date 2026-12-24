//! Notices when the design changes. The kernel tells it (inotify), nobody asks again and again.

use super::Design;
use rustix::{
    fs::{Mode, OFlags, fstat, inotify, open},
    io::Errno,
};
use std::{
    fs::File,
    io::Read,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::{Path, PathBuf},
};

/// A design has a few kilobytes.
const LARGEST: u64 = 256 << 10;

/// The file of the design, and the ear for it.
pub(crate) struct Watch {
    file: PathBuf,
    ear: OwnedFd,
    /// The folder that is listened to: the one of the file, or as long as that is missing, one above it.
    at: Option<(PathBuf, i32)>,
    text: Option<String>,
}

impl Watch {
    /// The design of the person whose session this is. `None` when it cannot be followed.
    pub fn of_the_person() -> Option<Self> {
        let set = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let config = set("XDG_CONFIG_HOME").or_else(|| Some(set("HOME")?.join(".config")))?;
        Self::new(config.join("hale/look.json"))
    }

    fn new(file: PathBuf) -> Option<Self> {
        let ear = inotify::init(inotify::CreateFlags::CLOEXEC | inotify::CreateFlags::NONBLOCK).ok()?;
        let mut watch = Self { file, ear, at: None, text: None };
        // First listen, then read: what changes in between is heard.
        watch.listen();
        watch.text = contents(&watch.file);
        Some(watch)
    }

    /// Readable when [`Watch::changed`] should be called.
    pub fn ear(&self) -> BorrowedFd<'_> {
        self.ear.as_fd()
    }

    /// The design as it was read last. `None` means the one of Hale.
    pub fn design(&self) -> Option<Design> {
        Design::read(self.text.as_deref()?)
    }

    /// Whether the file says something else than before.
    pub fn changed(&mut self) -> bool {
        let mut room = [0; 4096];
        loop {
            match rustix::io::read(&self.ear, &mut room) {
                Ok(n) if n > 0 => {}
                Err(Errno::INTR) => {}
                _ => break,
            }
        }
        self.listen();
        let text = contents(&self.file);
        let new = text != self.text;
        self.text = text;
        new
    }

    /// Listens to the nearest folder that exists. One that has just been made is gone into, down to the last.
    fn listen(&mut self) {
        use inotify::WatchFlags as W;
        let made = W::CREATE | W::MOVED_TO | W::ONLYDIR;
        let gone = W::DELETE_SELF | W::MOVE_SELF;
        let last = made | gone | W::CLOSE_WRITE | W::MOVED_FROM | W::DELETE;
        // Between looking and listening a folder can be made: until nothing changes any more.
        for _ in 0..8 {
            let near = self.file.ancestors().skip(1).find(|p| p.is_dir()).map(Path::to_owned);
            let Some(near) = near else { return };
            let flags = if self.file.parent() == Some(&near) { last } else { made | gone };
            let Ok(id) = inotify::add_watch(&self.ear, &near, flags) else { return };
            let before = self.at.replace((near.clone(), id));
            if let Some((_, old)) = before.as_ref().filter(|b| b.1 != id) {
                let _ = inotify::remove_watch(&self.ear, *old);
            }
            if before.is_some_and(|b| b == (near, id)) {
                return;
            }
        }
    }
}

/// The text of an ordinary file of a sensible size.
fn contents(path: &Path) -> Option<String> {
    let file = open(path, OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NONBLOCK | OFlags::NOCTTY, Mode::empty()).ok()?;
    let ordinary = rustix::fs::FileType::from_raw_mode(fstat(&file).ok()?.st_mode).is_file();
    let mut text = String::new();
    let read = File::from(file).take(LARGEST + 1).read_to_string(&mut text).ok()?;
    (ordinary && read as u64 <= LARGEST).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use std::fs;

    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("hale-ui-look-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join(".config/hale/look.json")
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn rings(w: &Watch, ms: i64) -> bool {
        let limit = Timespec { tv_sec: 0, tv_nsec: ms * 1_000_000 };
        poll(&mut [PollFd::from_borrowed_fd(w.ear(), PollFlags::IN)], Some(&limit)).unwrap() > 0
    }

    /// Replaces the file in one step, as hale-design does.
    fn put(file: &Path, text: &str) {
        fs::write(file.with_extension("new"), text).unwrap();
        fs::rename(file.with_extension("new"), file).unwrap();
    }

    #[test]
    fn a_change_is_heard_and_silence_costs_nothing() {
        let home = Home::new("change");
        fs::create_dir_all(home.file().parent().unwrap()).unwrap();
        put(&home.file(), r#"{"radius":9}"#);
        let mut w = Watch::new(home.file()).unwrap();
        assert_eq!(w.design().unwrap().radius, 9.0);
        assert!(!w.changed() && !rings(&w, 30), "nothing happened");

        put(&home.file(), r#"{"radius":14}"#);
        assert!(rings(&w, 900) && w.changed());
        assert_eq!(w.design().unwrap().radius, 14.0);
        // Another file beside it, and the same words again.
        fs::write(home.0.join(".config/hale/other"), "x").unwrap();
        put(&home.file(), r#"{"radius":14}"#);
        assert!(!w.changed());

        fs::write(home.file(), "{ broken").unwrap();
        assert!(w.changed() && w.design().is_none());
        fs::remove_file(home.file()).unwrap();
        assert!(rings(&w, 900) && w.changed() && w.design().is_none());
    }

    #[test]
    fn folders_that_come_later_and_go_again_are_followed() {
        let home = Home::new("later");
        let mut w = Watch::new(home.file()).unwrap();
        assert!(w.design().is_none());
        for round in 1..=2 {
            fs::create_dir(home.0.join(".config")).unwrap();
            assert!(rings(&w, 900));
            w.changed();
            fs::create_dir(home.0.join(".config/hale")).unwrap();
            assert!(rings(&w, 900));
            w.changed();
            put(&home.file(), &format!(r#"{{"radius":{round}}}"#));
            assert!(rings(&w, 900) && w.changed());
            assert_eq!(w.design().unwrap().radius, round as f32);
            fs::remove_dir_all(home.0.join(".config")).unwrap();
            assert!(rings(&w, 900) && w.changed() && w.design().is_none());
        }
    }

    #[test]
    fn only_an_ordinary_file_of_a_sensible_size_is_read() {
        let home = Home::new("odd");
        fs::create_dir_all(home.file()).unwrap();
        assert!(contents(&home.file()).is_none(), "a folder");
        fs::remove_dir(home.file()).unwrap();
        rustix::fs::mknodat(rustix::fs::CWD, home.file(), rustix::fs::FileType::Fifo, Mode::RUSR, 0).unwrap();
        assert!(contents(&home.file()).is_none(), "a pipe does not hold it up");
        fs::remove_file(home.file()).unwrap();
        fs::write(home.file(), vec![b' '; LARGEST as usize + 1]).unwrap();
        assert!(contents(&home.file()).is_none(), "too large");
        fs::write(home.file(), [0xFF, 0xFE]).unwrap();
        assert!(contents(&home.file()).is_none(), "no text");
    }
}
