//! Whether a person's hand is behind the keys of a keyboard, as far as that can be known.
//!
//! There are two ways around a hand:
//!
//! * A program makes up a keyboard. Those live under `/devices/virtual`, whatever they call themselves, and do
//!   not count. One kind has to: keyboards over Bluetooth, which many computers have and nothing else. The
//!   Bluetooth service of the system receives their keys and hands them to the kernel through `/dev/uhid`. They
//!   count as long as root alone may open that file, because then no other program can have made them.
//! * A program writes into a real one. Whoever may write to `/dev/input/eventN` can press its keys, and taking
//!   the keyboard away from all others does not stop that: what is written reaches the one who holds it. The
//!   person's programs get that right for game controllers, and some keyboards count as one.

use super::sys;
use rustix::{
    fs::{Stat, fgetxattr, fstat, lgetxattr, stat},
    io::{self, Errno},
    ioctl::opcode,
};
use std::{
    fmt, fs,
    os::fd::AsFd,
    path::{Path, PathBuf},
};

/// The bus of Bluetooth, as the kernel numbers it.
const BLUETOOTH: u16 = 5;
/// Where root makes up devices of its own from what it hears elsewhere.
const UHID: &str = "/dev/uhid";
/// The access list of a file.
const LIST: &str = "system.posix_acl_access";

/// Why the keys of a keyboard prove nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doubt {
    /// A program made it up, or nobody knows where it comes from.
    MadeUp,
    /// It says it is connected over Bluetooth, but not only root can make up such keyboards.
    Uhid,
    /// Not only root may write to it.
    Writable,
}

impl fmt::Display for Doubt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Doubt::MadeUp => "a program made it up",
            Doubt::Uhid => "/dev/uhid is open to others than root, so any program could have made it up",
            Doubt::Writable => "others than root may write to it, so any program could press its keys",
        })
    }
}

/// What speaks against the input device behind `fd`, which is called `name` in `/sys/class/input`.
pub(super) fn doubt(fd: impl AsFd, name: &Path) -> Option<Doubt> {
    let Ok(place) = fs::canonicalize(Path::new("/sys/class/input").join(name)) else { return Some(Doubt::MadeUp) };
    match origin(&place) {
        Origin::Hardware => {}
        Origin::Uhid if bus(&fd) == Some(BLUETOOTH) => {
            let own = stat(UHID).is_ok_and(|s| s.st_uid == 0 && s.st_mode & 0o077 == 0);
            if !own || !matches!(list(|to| lgetxattr(UHID, LIST, to)), Ok(l) if l.is_empty()) {
                return Some(Doubt::Uhid);
            }
        }
        Origin::Uhid | Origin::Program => return Some(Doubt::MadeUp),
    }
    let Ok(node) = fstat(&fd) else { return Some(Doubt::Writable) };
    let open = match list(|to| fgetxattr(&fd, LIST, to)) {
        Ok(list) => is_open(&node, &list, &has_members),
        Err(_) => true,
    };
    // While another terminal is in front the list is empty, but a program may still hold what it opened before.
    (open || is_lent(&node)).then_some(Doubt::Writable)
}

#[derive(Debug, PartialEq, Eq)]
enum Origin {
    Hardware,
    Uhid,
    Program,
}

fn origin(place: &Path) -> Origin {
    if place.starts_with("/sys/devices/virtual/misc/uhid") {
        Origin::Uhid
    } else if place.starts_with("/sys/devices/virtual") || !place.starts_with("/sys/devices") {
        Origin::Program
    } else {
        Origin::Hardware
    }
}

/// Which bus the device names as its own. Anybody can claim anything here.
fn bus(fd: impl AsFd) -> Option<u16> {
    let mut id = [0u16; 4];
    // SAFETY: EVIOCGID fills four numbers of 16 bits: bus, vendor, product, version.
    unsafe { sys::value(fd, opcode::read::<[u16; 4]>(b'E', 0x02), &mut id) }.ok()?;
    Some(id[0])
}

/// Reads an access list; empty when there is none.
fn list(get: impl FnOnce(&mut [u8]) -> io::Result<usize>) -> io::Result<Vec<u8>> {
    let mut buffer = vec![0; 4096];
    match get(&mut buffer) {
        Ok(n) => {
            buffer.truncate(n);
            Ok(buffer)
        }
        Err(Errno::NODATA | Errno::OPNOTSUPP) => Ok(Vec::new()),
        Err(e) => Err(e),
    }
}

/// Whether anybody besides root may write to a file with these rights. `members`: whether anybody besides
/// root is in a group.
fn is_open(node: &Stat, list: &[u8], members: &dyn Fn(u32) -> bool) -> bool {
    const WRITE: u16 = 2;
    if node.st_uid != 0 || node.st_mode & 0o002 != 0 {
        return true;
    }
    if list.is_empty() {
        return node.st_mode & 0o020 != 0 && members(node.st_gid);
    }
    // A version number, then entries: what kind, which rights, who.
    let (Some((version, entries)), 4) = (list.split_first_chunk::<4>(), list.len() % 8) else { return true };
    if u32::from_le_bytes(*version) != 2 {
        return true;
    }
    let two = |a, b| u16::from_le_bytes([a, b]);
    let entries =
        || entries.as_chunks::<8>().0.iter().map(|e| (two(e[0], e[1]), two(e[2], e[3]), [e[4], e[5], e[6], e[7]]));
    let mask = entries().find(|e| e.0 == 0x10).map_or(u16::MAX, |e| e.1);
    entries().any(|(kind, rights, who)| {
        let (writes, who) = (rights & mask & WRITE != 0, u32::from_le_bytes(who));
        match kind {
            0x01 | 0x10 => false,
            0x02 => writes && who != 0,
            0x04 => writes && members(node.st_gid),
            0x08 => writes && members(who),
            _ => rights & WRITE != 0,
        }
    })
}

/// Whether logind gives the device to whoever sits at the computer, while that session is in front.
fn is_lent(node: &Stat) -> bool {
    let (major, minor) = (rustix::fs::major(node.st_rdev), rustix::fs::minor(node.st_rdev));
    fs::read(format!("/run/udev/data/c{major}:{minor}"))
        .is_ok_and(|about| about.split(|b| *b == b'\n').any(|line| line == b"Q:uaccess"))
}

/// Whether anybody but root is in a group. The system's own accounts are in a second pair of files.
fn has_members(group: u32) -> bool {
    let read = |name: &str| {
        ["/etc", "/usr/lib"].map(|d| fs::read_to_string(PathBuf::from(d).join(name)).unwrap_or_default()).join("\n")
    };
    in_group(group, &read("group"), &read("passwd"))
}

fn in_group(group: u32, groups: &str, people: &str) -> bool {
    let id = |line: &str| line.split(':').nth(2)?.parse::<u32>().ok();
    let listed =
        |line: &str| line.split(':').nth(3).is_some_and(|all| all.split(',').any(|m| !matches!(m.trim(), "" | "root")));
    let first = |line: &str| line.split(':').nth(3)?.parse::<u32>().ok();
    groups.lines().any(|l| id(l) == Some(group) && listed(l))
        || people.lines().any(|l| first(l) == Some(group) && id(l) != Some(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_hardware_and_what_root_makes_can_count() {
        let is = |place: &str| origin(Path::new(place));
        assert_eq!(is("/sys/devices/platform/i8042/serio0/input/input3/event3"), Origin::Hardware);
        assert_eq!(
            is("/sys/devices/pci0000:00/0000:00:14.0/usb1/1-2/1-2:1.0/0003:04D9.1/input/input9/event7"),
            Origin::Hardware
        );
        assert_eq!(is("/sys/devices/virtual/input/input20/event12"), Origin::Program);
        assert_eq!(is("/sys/devices/virtual/misc/uhid/0005:05AC:0255.0004/input/input21/event13"), Origin::Uhid);
        assert_eq!(is("/sys/devices/virtual/misc/uhid2/input/input21/event13"), Origin::Program);
        assert_eq!(is("/tmp/sys/devices/pci0000:00/event1"), Origin::Program);
    }

    fn node(uid: u32, mode: u32) -> Stat {
        let mut node = stat("/dev/null").unwrap();
        (node.st_uid, node.st_gid, node.st_mode) = (uid, 104, 0o020_000 | mode);
        node
    }

    /// An access list as the kernel hands it out.
    fn acl(entries: &[(u16, u16, u32)]) -> Vec<u8> {
        let mut out = 2u32.to_le_bytes().to_vec();
        for (kind, rights, who) in entries {
            out.extend(kind.to_le_bytes());
            out.extend(rights.to_le_bytes());
            out.extend(who.to_le_bytes());
        }
        out
    }

    #[test]
    fn whoever_may_write_can_press_keys() {
        let (nobody, somebody) = (|_: u32| false, |g: u32| g == 104);
        let none = u32::MAX;
        assert!(!is_open(&node(0, 0o660), &[], &nobody), "as udev leaves a keyboard");
        assert!(is_open(&node(0, 0o660), &[], &somebody), "people are in the group input");
        assert!(!is_open(&node(0, 0o640), &[], &somebody));
        assert!(is_open(&node(0, 0o662), &[], &nobody));
        assert!(is_open(&node(1000, 0o600), &[], &nobody));

        // What logind writes for the person at the computer: user::rw- user:1000:rw- group::rw- mask::rw- other::---
        let lent =
            |rights, mask| acl(&[(1, 6, none), (2, rights, 1000), (4, 6, none), (0x10, mask, none), (0x20, 0, none)]);
        assert!(is_open(&node(0, 0o660), &lent(6, 6), &nobody));
        assert!(!is_open(&node(0, 0o660), &lent(4, 6), &nobody), "reading presses nothing");
        assert!(!is_open(&node(0, 0o640), &lent(6, 4), &nobody), "the mask takes the right away");
        assert!(!is_open(
            &node(0, 0o660),
            &acl(&[(1, 6, none), (2, 6, 0), (4, 0, none), (0x10, 6, none), (0x20, 0, none)]),
            &nobody
        ));
        assert!(is_open(
            &node(0, 0o660),
            &acl(&[(1, 6, none), (4, 0, none), (8, 6, 104), (0x10, 6, none), (0x20, 0, none)]),
            &somebody
        ));
        // What is not understood is not trusted.
        assert!(is_open(&node(0, 0o660), &[2, 0, 0, 0, 1], &nobody));
        assert!(is_open(&node(0, 0o660), &[3, 0, 0, 0], &nobody));
    }

    #[test]
    fn groups_are_counted_with_everybody_in_them() {
        let groups = "root:x:0:\ninput:x:104:\nvideo:x:39:deniz,root\nwheel:x:10:root\nodd\n";
        let people = "root:x:0:0:root:/root:/bin/sh\ndeniz:x:1000:1000::/home/deniz:/bin/fish\nkeys:x:900:105::/:/sbin/nologin\n";
        assert!(!in_group(104, groups, people));
        assert!(in_group(39, groups, people));
        assert!(!in_group(10, groups, people) && !in_group(0, groups, people), "root alone does not count");
        assert!(in_group(105, groups, people), "it is the first group of an account");
    }

    #[test]
    fn a_file_without_a_list_has_none() {
        let file = fs::File::open("/dev/null").unwrap();
        assert_eq!(list(|to| fgetxattr(&file, LIST, to)), Ok(Vec::new()));
        assert_eq!(list(|to| lgetxattr("/dev/null", LIST, to)), Ok(Vec::new()));
        assert_eq!(doubt(&file, Path::new("event4000")), Some(Doubt::MadeUp));
    }
}
