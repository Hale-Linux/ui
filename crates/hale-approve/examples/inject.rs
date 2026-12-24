//! A program that pretends to be a keyboard, as malware would, for tests in a virtual machine:
//!
//!     inject [KIND] NUMBER...
//!
//! presses the keys with these numbers together for three seconds. KIND is how the keyboard is made up:
//!
//!     usb          through /dev/uinput, and it says that it is connected over USB
//!     bluetooth    the same, but it says Bluetooth
//!     uhid         through /dev/uhid and over Bluetooth, as the Bluetooth service does it for real ones
//!     uhid-usb     the same, but it says USB
//!
//! Only what root makes with `uhid` may count.

use rustix::ioctl::opcode;
use std::{
    fs::{File, OpenOptions},
    io::{self, Write},
    os::fd::AsRawFd,
    thread::sleep,
    time::Duration,
};

const KEY: u16 = 1;
const USB: u16 = 3;
const BLUETOOTH: u16 = 5;

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let keys: Vec<u16> = args.iter().filter_map(|a| a.parse().ok()).collect();
    match args.first().map(String::as_str) {
        Some("bluetooth") => uinput(&keys, BLUETOOTH),
        Some("uhid") => uhid(&keys, BLUETOOTH),
        Some("uhid-usb") => uhid(&keys, USB),
        _ => uinput(&keys, USB),
    }
}

/// Waits until the keyboard is known, then presses and lets go.
fn play(mut press: impl FnMut(bool) -> io::Result<()>) -> io::Result<()> {
    sleep(Duration::from_millis(1500));
    println!("a keyboard that nobody has touched");
    press(true)?;
    sleep(Duration::from_secs(3));
    press(false)?;
    println!("pressed and let go");
    sleep(Duration::from_millis(500));
    Ok(())
}

fn uinput(keys: &[u16], bus: u16) -> io::Result<()> {
    let mut device = OpenOptions::new().write(true).open("/dev/uinput")?;
    let ask = |code: u32, value: libc::c_ulong| {
        // SAFETY: these requests of /dev/uinput take a number, or a pointer to `setup` below.
        match unsafe { libc::ioctl(device.as_raw_fd(), code.into(), value) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    };
    ask(opcode::write::<i32>(b'U', 100), KEY.into())?;
    // Every key that a real keyboard has.
    (1..120).try_for_each(|key| ask(opcode::write::<i32>(b'U', 101), key))?;
    // struct uinput_setup: bus, vendor, product, version, a name of 80 letters, a number.
    let mut setup = [0u8; 92];
    setup[..2].copy_from_slice(&bus.to_ne_bytes());
    setup[8..11].copy_from_slice(b"Kbd");
    ask(opcode::write::<[u8; 92]>(b'U', 3), setup.as_ptr().expose_provenance() as libc::c_ulong)?;
    ask(opcode::none(b'U', 1), 0)?;
    play(|down| {
        for (kind, key, value) in keys.iter().map(|k| (KEY, *k, down.into())).chain([(0, 0, 0)]) {
            let mut event = [0u8; 24];
            event[16..18].copy_from_slice(&kind.to_ne_bytes());
            event[18..20].copy_from_slice(&key.to_ne_bytes());
            event[20..].copy_from_slice(&i32::to_ne_bytes(value));
            device.write_all(&event)?;
        }
        Ok(())
    })
}

/// What a plain keyboard says about itself: a byte of modifiers, a byte of nothing, six keys.
const REPORTS: [u8; 43] = [
    0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x05, 0x07, 0x19, 0xe0, 0x29, 0xe7, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95,
    0x08, 0x81, 0x02, 0x95, 0x01, 0x75, 0x08, 0x81, 0x01, 0x95, 0x06, 0x75, 0x08, 0x15, 0x00, 0x25, 0x65, 0x19, 0x00,
    0x29, 0x65, 0x81, 0x00, 0xc0,
];

fn uhid(keys: &[u16], bus: u16) -> io::Result<()> {
    const CREATE: u32 = 11;
    const INPUT: u32 = 12;
    let device = OpenOptions::new().read(true).write(true).open("/dev/uhid")?;
    let send = |kind: u32, body: &[u8]| {
        // struct uhid_event has always the same size.
        let mut event = vec![0u8; 4 + 128 + 64 + 64 + 2 + 2 + 16 + 4096];
        event[..4].copy_from_slice(&kind.to_ne_bytes());
        event[4..4 + body.len()].copy_from_slice(body);
        (&device as &File).write_all(&event)
    };
    // struct uhid_create2_req: name, place, serial, size of the description, bus, vendor, product, version,
    // country, the description.
    let mut create = vec![0u8; 256];
    create[..3].copy_from_slice(b"Kbd");
    create.extend((REPORTS.len() as u16).to_ne_bytes());
    create.extend(bus.to_ne_bytes());
    create.extend([0x1234u32, 0x5678, 1, 0].iter().flat_map(|n| n.to_ne_bytes()));
    create.extend(REPORTS);
    send(CREATE, &create)?;
    // The numbers that a keyboard uses for these keys: modifiers are bits, the others have a place each.
    let (mut modifiers, mut others) = (0u8, Vec::new());
    for key in keys {
        match key {
            29 => modifiers |= 1,
            42 => modifiers |= 2,
            56 => modifiers |= 4,
            1 => others.push(0x29),
            28 => others.push(0x28),
            _ => return Err(io::Error::other("only Ctrl, Shift, Alt, Esc and Enter")),
        }
    }
    play(|down| {
        let mut report = [0u8; 8];
        if down {
            report[0] = modifiers;
            report[2..2 + others.len()].copy_from_slice(&others);
        }
        let mut body = 8u16.to_ne_bytes().to_vec();
        body.extend(report);
        send(INPUT, &body)
    })
}
