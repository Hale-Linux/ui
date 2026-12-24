//! The surface on the desktop: its size in real pixels, its buffers, and drawing into them.

use crate::{
    app::App,
    engine::Engine,
    geom::{Damage, Px},
};
use smithay_client_toolkit::{
    compositor::FrameCallbackData,
    shm::{
        Shm,
        slot::{Buffer, SlotPool},
    },
};
use std::io;
use wayland_client::{
    QueueHandle,
    protocol::{wl_shm::Format, wl_surface::WlSurface},
};
use wayland_protocols::wp::viewporter::client::wp_viewport::WpViewport;

struct Page {
    buffer: Buffer,
    old: Damage,
}

pub(super) struct Canvas {
    wl: WlSurface,
    /// Lets a buffer of real pixels stand for a size in logical units, whatever the scale.
    viewport: Option<WpViewport>,
    pool: SlotPool,
    pages: Vec<Page>,
    logical: (u32, u32),
    scale: f32,
    ready: bool,
    /// There is something to draw.
    stale: bool,
    /// The desktop has not shown the last picture yet.
    waiting: bool,
    was_shown: bool,
}

impl Canvas {
    pub fn new(wl: WlSurface, viewport: Option<WpViewport>, shm: &Shm) -> io::Result<Self> {
        let pool = SlotPool::new(4096, shm).map_err(io::Error::other)?;
        Ok(Self {
            wl,
            viewport,
            pool,
            pages: Vec::new(),
            logical: (1, 1),
            scale: 1.0,
            ready: false,
            stale: true,
            waiting: false,
            was_shown: false,
        })
    }

    pub fn wl(&self) -> &WlSurface {
        &self.wl
    }

    /// Whether whole and broken scales both work.
    pub fn takes_fractions(&self) -> bool {
        self.viewport.is_some()
    }

    pub fn configured(&mut self, logical: (u32, u32)) {
        self.ready = true;
        if self.logical != logical {
            self.logical = logical;
            self.forget();
        }
    }

    pub fn scaled(&mut self, scale: f32) {
        if scale > 0.0 && self.scale != scale {
            self.scale = scale;
            self.forget();
        }
    }

    fn forget(&mut self) {
        self.pages.clear();
        self.stale = true;
    }

    pub fn is_ready(&self) -> bool {
        self.ready
    }

    pub fn can_draw(&self) -> bool {
        self.ready && !self.waiting
    }

    pub fn shown(&mut self) {
        self.waiting = false;
        self.was_shown = true;
    }

    /// Whether the desktop ever showed a picture of it.
    pub fn was_shown(&self) -> bool {
        self.was_shown
    }

    /// Width and height in real pixels, and the scale.
    pub fn size(&self) -> (i32, i32, f32) {
        let px = |v: u32| ((v as f32 * self.scale).round() as i32).clamp(1, 16384);
        (px(self.logical.0), px(self.logical.1), self.scale)
    }

    pub fn stale(&mut self, damage: &Damage) {
        self.stale |= !damage.is_empty();
        for p in &mut self.pages {
            p.old.extend(damage);
        }
    }

    /// A buffer the desktop does not read from at this moment.
    fn page(&mut self) -> io::Result<usize> {
        let (w, h, _) = self.size();
        let free = |p: &Page| !p.buffer.slot().has_active_buffers();
        if let Some(i) = self.pages.iter().position(free) {
            return Ok(i);
        }
        let (buffer, canvas) = self.pool.create_buffer(w, h, w * 4, Format::Argb8888).map_err(io::Error::other)?;
        canvas.fill(0);
        let mut old = Damage::default();
        old.add(Px::new(0, 0, w, h));
        self.pages.push(Page { buffer, old });
        Ok(self.pages.len() - 1)
    }

    /// Draws what changed and hands it over, unless the desktop is still busy with the last picture.
    pub fn draw<A: App>(&mut self, engine: &mut Engine<A>, queue: &QueueHandle<super::Client>) -> io::Result<()> {
        if !self.can_draw() || !self.stale {
            return Ok(());
        }
        let (w, _, _) = self.size();
        let i = self.page()?;
        let page = &mut self.pages[i];
        let damage = std::mem::take(&mut page.old);
        let Some(canvas) = page.buffer.canvas(&mut self.pool) else { return Ok(()) };
        for area in damage.rects() {
            engine.paint(0, *area, |y, x, row| {
                let at = (y * w + x) as usize * 4;
                for (to, from) in canvas[at..at + row.len() * 4].as_chunks_mut().0.iter_mut().zip(row) {
                    *to = from.to_ne_bytes();
                }
            });
            self.wl.damage_buffer(area.x0, area.y0, area.w(), area.h());
        }
        page.buffer.attach_to(&self.wl).map_err(io::Error::other)?;
        match &self.viewport {
            Some(v) => v.set_destination(self.logical.0 as i32, self.logical.1 as i32),
            None => self.wl.set_buffer_scale(self.scale as i32),
        }
        self.wl.frame(queue, FrameCallbackData(self.wl.clone()));
        self.wl.commit();
        self.waiting = true;
        self.stale = false;
        Ok(())
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        if let Some(v) = &self.viewport {
            v.destroy();
        }
    }
}
