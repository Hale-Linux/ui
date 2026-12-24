//! Who opens the devices: this program itself, or the seat manager for it.

use rustix::{
    fs::{Mode, OFlags, open},
    io,
};
use std::{
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::Path,
};

#[cfg(feature = "seat")]
use super::session::Session;
#[cfg(feature = "seat")]
use std::rc::Rc;

/// The way to the devices.
#[derive(Clone, Default)]
pub(super) struct Access {
    /// The login session that lends them. Without one the program has the right to open them itself.
    #[cfg(feature = "seat")]
    pub session: Option<Rc<Session>>,
}

/// An open device.
pub(super) struct Handle {
    fd: OwnedFd,
    #[cfg(feature = "seat")]
    lender: Option<(Rc<Session>, i32)>,
}

impl Access {
    /// Opens a device.
    pub fn open(&self, path: &Path, flags: OFlags) -> io::Result<Handle> {
        #[cfg(feature = "seat")]
        if let Some(session) = &self.session {
            let (fd, number) = session.lend(path)?;
            return Ok(Handle { fd, lender: Some((session.clone(), number)) });
        }
        Handle::open(path, flags)
    }
}

impl Handle {
    /// Opens a device with the rights this program has.
    pub fn open(path: &Path, flags: OFlags) -> io::Result<Self> {
        let fd = open(path, flags | OFlags::CLOEXEC, Mode::empty())?;
        Ok(Self {
            fd,
            #[cfg(feature = "seat")]
            lender: None,
        })
    }

    /// Whether the seat manager opened it. It then decides who may use it at any moment.
    pub fn is_lent(&self) -> bool {
        #[cfg(feature = "seat")]
        return self.lender.is_some();
        #[cfg(not(feature = "seat"))]
        false
    }
}

impl AsFd for Handle {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

#[cfg(feature = "seat")]
impl Drop for Handle {
    fn drop(&mut self) {
        if let Some((session, number)) = &self.lender {
            session.take_back(*number);
        }
    }
}
