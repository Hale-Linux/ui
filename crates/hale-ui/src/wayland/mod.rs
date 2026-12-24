//! The back end for a Wayland desktop: a normal window, or an overlay above everything.
//!
//! [`run`] opens the surface, shows a program in it until it ends and closes it again. The desktop
//! decides about the size and the scale, fractions included; the picture is drawn in real pixels.

mod client;
mod dress;
mod keymap;
mod shell;
mod surface;

use crate::{
    app::App,
    engine::{Engine, Options},
    input::Event,
};
use client::Client;
use dress::Dress;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::{io, time::Instant};

/// What kind of surface a program gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Surface {
    /// A window with the desktop's own frame.
    Window {
        /// The title in the frame and the task switcher.
        title: String,
        /// The name of the desktop file without `.desktop`; gives the window its icon.
        app_id: String,
        /// The size it asks for, in logical units.
        size: (u32, u32),
        /// It cannot be made smaller than this.
        smallest: (u32, u32),
    },
    /// The whole screen, above all windows, with the keyboard to itself. What the page leaves
    /// transparent shows the desktop. When its monitor goes away it moves to another one.
    Overlay {
        /// What the desktop calls it, for its rules: `hale-auth`.
        name: String,
    },
}

/// What [`run`] returns when the person closed the window with the desktop's own means.
pub const CLOSED: i32 = 0;

/// A surface nobody can see gets no frames. Its program still hears messages and timers, this many
/// milliseconds apart if something moves on it.
const HIDDEN: f64 = 250.0;

fn failed(e: impl std::error::Error + Send + Sync + 'static) -> io::Error {
    io::Error::other(e)
}

/// Shows a program on the desktop until it quits, and returns its exit code. A window follows the design in
/// `~/.config/hale/look.json`, also when it changes; an overlay always looks like Hale.
pub fn run<A: App>(app: A, options: Options, surface: Surface) -> io::Result<i32> {
    let (mut client, mut queue) = Client::connect(&surface)?;
    let start = Instant::now();
    let now = |start: Instant| start.elapsed().as_secs_f64() * 1000.0;
    // The first page needs to know how large it is.
    while !client.surface.is_ready() {
        queue.blocking_dispatch(&mut client).map_err(failed)?;
        client.come_back(&queue.handle())?;
        if client.closed {
            return Ok(CLOSED);
        }
    }
    let mut engine = Engine::new(app, options);
    let mut dress = Dress::of(&surface);
    dress.put_on(&mut engine);
    let mut size = (0, 0, 0.0f32);
    let (mut rung, mut catch_up) = (false, 0.0);
    loop {
        queue.dispatch_pending(&mut client).map_err(failed)?;
        client.come_back(&queue.handle())?;
        let time = now(start);
        client.repeat(time);
        let (width, height, scale) = client.surface.size();
        let zoom = dress.zoom((width as f32 / scale, height as f32 / scale));
        if client.surface.is_ready() && (width, height, scale * zoom) != size {
            size = (width, height, scale * zoom);
            engine.clear_screens();
            engine.add_screen(size.0, size.1, size.2);
        }
        for event in std::mem::take(&mut client.events) {
            engine.input(
                time,
                match event {
                    Event::Move { screen, x, y } => Event::Move { screen, x: x / zoom, y: y / zoom },
                    other => other,
                },
            );
        }
        if client.surface.can_draw() || rung || time >= catch_up {
            catch_up = time + HIDDEN;
            let damage = engine.frame(time);
            let _ = engine.requests();
            if let Some(code) = engine.ended() {
                return Ok(code);
            }
            if let Some(damage) = damage.first() {
                client.surface.stale(damage);
            }
            client.surface.draw(&mut engine, &queue.handle())?;
        }
        if client.closed {
            return Ok(CLOSED);
        }

        queue.flush().map_err(failed)?;
        // Messages that are already here have to be handled before sleeping.
        let Some(reading) = queue.prepare_read() else { continue };
        let wake = if client.surface.can_draw() { engine.wake_at() } else { engine.wake_at().max(catch_up) };
        let limit = (wake.min(client.repeats_at().unwrap_or(f64::INFINITY)) - now(start)).clamp(0.0, 3_600_000.0);
        // Rounded up: waking a moment early would only mean to wake twice.
        let limit = Timespec { tv_sec: (limit / 1000.0) as i64, tv_nsec: ((limit % 1000.0) * 1e6) as i64 + 1 };
        let desktop = reading.connection_fd();
        let bell = engine.bell();
        let listen = |fd| PollFd::from_borrowed_fd(fd, PollFlags::IN);
        let mut fds = vec![PollFd::new(&desktop, PollFlags::IN), listen(bell)];
        fds.extend(dress.ears().into_iter().map(listen));
        let _ = poll(&mut fds, Some(&limit));
        let [read, others @ ..] = &fds[..] else { unreachable!() };
        rung = !others[0].revents().is_empty();
        let (read, other) = (!read.revents().is_empty(), others[1..].iter().any(|f| !f.revents().is_empty()));
        if other {
            dress.look_again(&mut engine);
        }
        if !read {
            drop(reading);
            continue;
        }
        match reading.read() {
            Ok(_) => {}
            Err(wayland_client::backend::WaylandError::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(failed(e)),
        }
    }
}
