//! The conversation with greetd, in a thread of its own: PAM takes as long as it likes.

use crate::wire::{self, Reply, Request};
use std::{io, os::unix::net::UnixStream, path::PathBuf, sync::mpsc, thread};

/// What greetd said, or why it cannot be reached.
pub type Heard = Result<Reply, String>;

/// Starts the thread. It answers every request, in order, through `heard`.
pub fn start(socket: PathBuf, heard: impl Fn(Heard) + Send + 'static) -> io::Result<mpsc::Sender<Request>> {
    let (send, requests) = mpsc::channel::<Request>();
    thread::Builder::new().name("greetd".into()).spawn(move || {
        let mut greetd = None;
        for request in requests {
            let reply = ask(&mut greetd, &socket, &request);
            if reply.is_err() {
                greetd = None;
            }
            heard(reply.map_err(|e| e.to_string()));
        }
    })?;
    Ok(send)
}

fn ask(greetd: &mut Option<UnixStream>, socket: &PathBuf, request: &Request) -> io::Result<Reply> {
    let stream = match greetd {
        Some(stream) => stream,
        None => greetd.insert(UnixStream::connect(socket)?),
    };
    wire::ask(stream, request)
}
