//! A program that pretends to be a keyboard, as malware would: `inject NUMBER...` presses the keys with
//! these numbers together for three seconds. The approval screen must not notice.

use rustix::ioctl::opcode;
use std::{
    fs::OpenOptions,
    io::{self, Write},
    os::fd::AsRawFd,
    thread::sleep,
    time::Duration,
};

const KEY: u16 = 1;

fn main() -> io::Result<()> {
    let keys: Vec<u16> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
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
    setup[0] = 3;
    setup[8..15].copy_from_slice(b"USB Kbd");
    ask(opcode::write::<[u8; 92]>(b'U', 3), setup.as_ptr().expose_provenance() as libc::c_ulong)?;
    ask(opcode::none(b'U', 1), 0)?;
    sleep(Duration::from_millis(1500));
    println!("a keyboard that nobody has touched");
    let mut send = |value: i32| -> io::Result<()> {
        for (kind, key, value) in keys.iter().map(|k| (KEY, *k, value)).chain([(0, 0, 0)]) {
            let mut event = [0u8; 24];
            event[16..18].copy_from_slice(&kind.to_ne_bytes());
            event[18..20].copy_from_slice(&key.to_ne_bytes());
            event[20..].copy_from_slice(&value.to_ne_bytes());
            device.write_all(&event)?;
        }
        Ok(())
    };
    send(1)?;
    sleep(Duration::from_secs(3));
    send(0)?;
    println!("pressed and let go");
    sleep(Duration::from_millis(500));
    Ok(())
}
