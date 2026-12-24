//! The kernel's input devices, read directly.
//!
//! Used by the [`kms`](super) back end, and on its own by services that only wait for a few keys.

use super::{
    access::{Access, Handle},
    sys,
    trust::{self, Doubt},
};
use rustix::{
    fs::OFlags,
    io,
    ioctl::{Direction, opcode},
};
use std::{
    fs,
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
};

/// Where the devices are.
pub const DIR: &str = "/dev/input";

const SYN: u16 = 0;
const SYN_DROPPED: u16 = 3;
const KEY: u16 = 1;
const REL: u16 = 2;
const ABS: u16 = 3;
const LED: u16 = 0x11;
const CODES: usize = 0x300;

/// Lamps on a keyboard, as bits.
pub mod led {
    /// Num lock.
    pub const NUM: u8 = 1;
    /// Caps lock.
    pub const CAPS: u8 = 2;
}

/// Numbers of keys as the kernel counts them.
#[allow(missing_docs)]
pub mod key {
    pub const ESC: u16 = 1;
    pub const ENTER: u16 = 28;
    pub const LEFT_CTRL: u16 = 29;
    pub const LEFT_SHIFT: u16 = 42;
    pub const RIGHT_SHIFT: u16 = 54;
    pub const LEFT_ALT: u16 = 56;
    pub const CAPS_LOCK: u16 = 58;
    pub const F1: u16 = 59;
    pub const F10: u16 = 68;
    pub const NUM_LOCK: u16 = 69;
    pub const F11: u16 = 87;
    pub const F12: u16 = 88;
    pub const RIGHT_CTRL: u16 = 97;
    pub const RIGHT_ALT: u16 = 100;
}

/// A set of keys.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct KeySet([u8; CODES / 8]);

impl Default for KeySet {
    fn default() -> Self {
        Self([0; CODES / 8])
    }
}

impl KeySet {
    /// The keys with these numbers.
    pub fn of(codes: &[u16]) -> Self {
        let mut set = Self::default();
        codes.iter().for_each(|c| set.set(*c, true));
        set
    }

    /// Whether the key is in the set.
    pub fn has(&self, code: u16) -> bool {
        self.0.get(usize::from(code / 8)).is_some_and(|b| b & (1 << (code % 8)) != 0)
    }

    /// Puts a key in or takes it out.
    pub fn set(&mut self, code: u16, on: bool) {
        if let Some(b) = self.0.get_mut(usize::from(code / 8)) {
            *b = if on { *b | (1 << (code % 8)) } else { *b & !(1 << (code % 8)) };
        }
    }

    /// Whether no key is in it.
    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|b| *b == 0)
    }

    /// Every key in it.
    pub fn iter(&self) -> impl Iterator<Item = u16> + '_ {
        (0..CODES as u16).filter(|c| self.has(*c))
    }
}

/// What a device reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// A key went down (1), came up (0) or repeats (2).
    Key(u16, i32),
    /// The kernel had to drop events: ask [`Device::down`] what is still held.
    Dropped,
    /// Somebody switched a lamp, maybe this program: [`Device::lamps`] has what is lit now.
    Lamp,
}

/// An open input device.
pub struct Device {
    fd: Handle,
    path: PathBuf,
    keys: KeySet,
    pointer: bool,
}

#[repr(C)]
struct Mask {
    kind: u32,
    size: u32,
    codes: u64,
}

impl Device {
    /// Opens `/dev/input/eventN`.
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::through(&Access::default(), path.as_ref())
    }

    pub(super) fn through(access: &Access, path: &Path) -> io::Result<Self> {
        let path = path.to_owned();
        let flags = OFlags::NONBLOCK | OFlags::NOCTTY;
        // Writing is only needed for the lamps.
        let fd = access.open(&path, flags | OFlags::RDWR).or_else(|_| access.open(&path, flags | OFlags::RDONLY))?;
        let bits = |kind: u16| bits::<{ CODES / 8 }>(&fd, 0x20 + kind as u8);
        let kinds = bits(SYN)?[0];
        let has = |kind: u16| kinds & (1 << kind) != 0;
        let keys = KeySet(if has(KEY) { bits(KEY)? } else { [0; CODES / 8] });
        let xy = |kind: u16| has(kind) && bits(kind).is_ok_and(|b| b[0] & 3 == 3);
        let pointer = xy(REL) || (xy(ABS) && (0x100..0x160).any(|button| keys.has(button)));
        Ok(Self { fd, path, keys, pointer })
    }

    /// Every device there is, in the order they were plugged in.
    pub fn paths() -> Vec<PathBuf> {
        let number = |p: &Path| p.file_name()?.to_str()?.strip_prefix("event")?.parse::<u32>().ok();
        let mut all: Vec<_> = fs::read_dir(DIR)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some((number(&e.path())?, e.path())))
            .collect();
        all.sort();
        all.into_iter().map(|p| p.1).collect()
    }

    /// The path it was opened with.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether one can write with it: it has the keys from Esc to S, as udev defines a keyboard too.
    pub fn is_keyboard(&self) -> bool {
        (1..32).all(|c| self.keys.has(c))
    }

    /// Whether it moves a pointer.
    pub fn is_pointer(&self) -> bool {
        self.pointer
    }

    /// What speaks against a person's hand behind it. Ask again before something important is taken from its
    /// keys: who may write to a device can change while it is open.
    pub fn doubt(&self) -> Option<Doubt> {
        self.path.file_name().map_or(Some(Doubt::MadeUp), |name| trust::doubt(&self.fd, Path::new(name)))
    }

    /// Whether a person's hand is behind it, as far as that can be known.
    pub fn is_physical(&self) -> bool {
        self.doubt().is_none()
    }

    /// Takes the device away from every other program, or gives it back.
    pub fn grab(&self, on: bool) -> io::Result<()> {
        // SAFETY: EVIOCGRAB takes a number.
        unsafe { sys::number(&self.fd, opcode::write::<i32>(b'E', 0x90), usize::from(on)) }.map(drop)
    }

    /// Asks the kernel to pass on nothing but these keys. Everything else is never delivered, so it does
    /// not even wake the program.
    pub fn only(&self, keys: &KeySet) -> io::Result<()> {
        // The kernel wants whole machine words.
        let mut kinds = [0u8; 8];
        kinds[0] = 1 << KEY;
        for (kind, bits) in [(SYN, &kinds[..]), (KEY, &keys.0[..])] {
            let mut mask =
                Mask { kind: kind.into(), size: bits.len() as u32, codes: bits.as_ptr().expose_provenance() as u64 };
            // SAFETY: EVIOCSMASK reads a `Mask` whose pointer and size describe `bits`, which outlives the call.
            unsafe { sys::value(&self.fd, opcode::write::<Mask>(b'E', 0x93), &mut mask) }?;
        }
        Ok(())
    }

    /// The keys that are held at this moment.
    pub fn down(&self) -> KeySet {
        KeySet(bits(&self.fd, 0x18).unwrap_or([0; CODES / 8]))
    }

    /// The lamps that are lit, as [`led`] bits.
    pub fn lamps(&self) -> u8 {
        bits::<1>(&self.fd, 0x19).map_or(0, |b| b[0])
    }

    /// The lamps that it has.
    pub fn has_lamps(&self) -> u8 {
        // Without any lamp the kernel refuses to answer.
        bits::<1>(&self.fd, 0x20 + LED as u8).map_or(0, |b| b[0])
    }

    /// Lights the lamps.
    pub fn light(&self, lamps: u8) {
        let mut out = Vec::with_capacity(72);
        for (kind, code, value) in [(LED, 0, lamps & led::NUM), (LED, 1, (lamps & led::CAPS) >> 1), (SYN, 0, 0)] {
            out.extend_from_slice(&[0; 16]);
            out.extend_from_slice(&kind.to_ne_bytes());
            out.extend_from_slice(&u16::to_ne_bytes(code));
            out.extend_from_slice(&i32::from(value).to_ne_bytes());
        }
        let _ = io::write(&self.fd, &out);
    }

    /// Reads what happened since the last call. An error means that the device is gone.
    pub fn read(&self, mut each: impl FnMut(Input)) -> io::Result<()> {
        const EVENT: usize = 24;
        let mut buffer = [0u8; EVENT * 64];
        loop {
            let read = match io::read(&self.fd, &mut buffer) {
                Ok(0) => return Err(io::Errno::NODEV),
                Ok(n) => n,
                Err(io::Errno::AGAIN) => return Ok(()),
                Err(io::Errno::INTR) => continue,
                Err(e) => return Err(e),
            };
            for e in buffer[..read].as_chunks::<EVENT>().0 {
                let (kind, code) = (u16::from_ne_bytes([e[16], e[17]]), u16::from_ne_bytes([e[18], e[19]]));
                match (kind, code) {
                    (KEY, code) => each(Input::Key(code, i32::from_ne_bytes([e[20], e[21], e[22], e[23]]))),
                    (SYN, SYN_DROPPED) => each(Input::Dropped),
                    (LED, _) => each(Input::Lamp),
                    _ => {}
                }
            }
        }
    }
}

impl AsFd for Device {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

fn bits<const N: usize>(fd: impl AsFd, number: u8) -> io::Result<[u8; N]> {
    let mut out = [0; N];
    // SAFETY: the opcode carries the size of the buffer and the kernel writes no more than that.
    unsafe { sys::value(fd, opcode::from_components(Direction::Read, b'E', number, N), &mut out) }?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_sets_remember_their_keys() {
        let mut set = KeySet::of(&[key::ESC, key::RIGHT_ALT, 0x2ff]);
        assert!(set.has(1) && set.has(100) && set.has(0x2ff) && !set.has(2) && !set.has(9000));
        set.set(1, false);
        set.set(9000, true);
        assert_eq!(set.iter().collect::<Vec<_>>(), [100, 0x2ff]);
        assert!(!set.is_empty() && KeySet::default().is_empty());
    }

    #[test]
    fn the_mask_has_the_kernel_s_layout() {
        assert_eq!(std::mem::size_of::<Mask>(), 16);
        assert_eq!(opcode::write::<Mask>(b'E', 0x93), 0x4010_4593);
        assert_eq!(opcode::write::<i32>(b'E', 0x90), 0x4004_4590);
        assert_eq!(opcode::from_components(Direction::Read, b'E', 0x21, 96), 0x8060_4521);
    }
}
