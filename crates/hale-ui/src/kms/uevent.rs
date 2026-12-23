//! Tells when something is plugged in or taken out, straight from the kernel, with or without udev.

use rustix::{
    io,
    net::{
        AddressFamily, RecvFlags, SocketAddrAny, SocketFlags, SocketType, bind,
        netlink::{KOBJECT_UEVENT, SocketAddrNetlink},
        recvfrom, socket_with,
    },
};
use std::{
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::PathBuf,
};

/// Something about a device changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Uevent {
    /// `add`, `remove`, `change`.
    pub action: String,
    /// `input`, `drm`.
    pub subsystem: String,
    /// The device file, when there is one.
    pub node: Option<PathBuf>,
}

/// The kernel's announcements.
pub struct Uevents(OwnedFd);

impl Uevents {
    /// Starts listening.
    pub fn listen() -> io::Result<Self> {
        let flags = SocketFlags::CLOEXEC | SocketFlags::NONBLOCK;
        let socket = socket_with(AddressFamily::NETLINK, SocketType::DGRAM, flags, Some(KOBJECT_UEVENT))?;
        bind(&socket, &SocketAddrNetlink::new(0, 1))?;
        Ok(Self(socket))
    }

    /// Reads what happened since the last call.
    pub fn read(&self) -> Vec<Uevent> {
        let mut out = Vec::new();
        let mut buffer = vec![0u8; 8192];
        loop {
            match recvfrom(&self.0, &mut buffer[..], RecvFlags::empty()) {
                Ok((n, _, from)) => {
                    // Only the kernel itself has the number 0.
                    if from.is_some_and(from_kernel) {
                        out.extend(parse(&buffer[..n.min(8192)]));
                    }
                }
                Err(io::Errno::INTR) => {}
                // The queue overflowed: something happened, look at everything again.
                Err(io::Errno::NOBUFS) => {
                    for subsystem in ["drm", "input"] {
                        out.push(Uevent { action: "change".into(), subsystem: subsystem.into(), node: None });
                    }
                }
                Err(_) => return out,
            }
        }
    }
}

impl AsFd for Uevents {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

fn from_kernel(from: SocketAddrAny) -> bool {
    SocketAddrNetlink::try_from(from).is_ok_and(|a| a.pid() == 0)
}

fn parse(message: &[u8]) -> Option<Uevent> {
    let mut event = Uevent::default();
    for part in message.split(|b| *b == 0) {
        let Ok(part) = std::str::from_utf8(part) else { continue };
        match part.split_once('=') {
            Some(("ACTION", v)) => event.action = v.to_owned(),
            Some(("SUBSYSTEM", v)) => event.subsystem = v.to_owned(),
            Some(("DEVNAME", v)) if !v.contains("..") => event.node = Some(PathBuf::from("/dev").join(v)),
            _ => {}
        }
    }
    (!event.action.is_empty() && !event.subsystem.is_empty()).then_some(event)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announcements_are_understood() {
        let text = b"add@/devices/pci/usb1/input/input9/event7\0ACTION=add\0DEVPATH=/devices/x\0SUBSYSTEM=input\0MAJOR=13\0DEVNAME=input/event7\0SEQNUM=9\0";
        let event = parse(text).unwrap();
        assert_eq!((event.action.as_str(), event.subsystem.as_str()), ("add", "input"));
        assert_eq!(event.node, Some("/dev/input/event7".into()));
        assert_eq!(parse(b"libudev\0\xfe\xed\xca\xfe"), None);
        assert_eq!(parse(b"ACTION=add\0SUBSYSTEM=drm\0DEVNAME=../../etc/passwd\0").unwrap().node, None);
    }
}
