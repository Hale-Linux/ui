//! Messages from other threads. The back end sleeps until one arrives.

use rustix::event::{EventfdFlags, eventfd};
use std::{
    collections::VecDeque,
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    sync::{Arc, Mutex, PoisonError},
};

struct Letters<M> {
    queue: Mutex<VecDeque<M>>,
    bell: OwnedFd,
}

/// Sends messages to the program from any thread; made by [`Cx::sender`](crate::Cx::sender).
pub struct Sender<M>(Arc<Letters<M>>);

impl<M> Clone for Sender<M> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<M> Sender<M> {
    pub(crate) fn new() -> Self {
        let bell = eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK).expect("the kernel gives us an eventfd");
        Self(Arc::new(Letters { queue: Mutex::default(), bell }))
    }

    /// Hands over a message; the program gets it as soon as it is idle.
    pub fn send(&self, message: M) {
        self.0.queue.lock().unwrap_or_else(PoisonError::into_inner).push_back(message);
        let _ = rustix::io::write(&self.0.bell, &1u64.to_ne_bytes());
    }

    pub(crate) fn take(&self) -> VecDeque<M> {
        let mut count = [0; 8];
        let _ = rustix::io::read(&self.0.bell, &mut count);
        std::mem::take(&mut *self.0.queue.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub(crate) fn bell(&self) -> BorrowedFd<'_> {
        self.0.bell.as_fd()
    }
}
