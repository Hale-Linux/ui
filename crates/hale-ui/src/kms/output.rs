//! One monitor: its buffers, and bringing a new picture onto it.

use super::{
    card::{Card, Plan},
    pointer::Sprite,
};
use crate::{
    app::App,
    engine::Engine,
    geom::{Damage, Px},
};
use drm::{
    buffer::{Buffer as _, DrmFourcc},
    control::{ClipRect, Device as _, PageFlipFlags, dumbbuffer::DumbBuffer, dumbbuffer::DumbMapping, framebuffer},
};
use std::{
    io,
    time::{Duration, Instant},
};

struct Buffer {
    handle: DumbBuffer,
    map: DumbMapping<'static>,
    fb: framebuffer::Handle,
    /// What is still from an older picture.
    old: Damage,
}

pub(super) struct Output {
    pub plan: Plan,
    pub scale: f32,
    pub size: Px,
    buffers: Vec<Buffer>,
    front: usize,
    waiting: Option<Instant>,
    /// Our picture is on the monitor, and no longer the one from before.
    ours: bool,
}

impl Output {
    /// Gets a monitor ready. One that is off shows black from here on; one that runs already keeps its
    /// picture until the first one of ours is drawn, unless `at_once`.
    pub fn new(card: &Card, plan: Plan, scale: f32, at_once: bool) -> io::Result<Self> {
        let (w, h) = plan.mode.size();
        let size = Px::new(0, 0, w.into(), h.into());
        let at_once = at_once || !plan.running;
        let mut out = Self { plan, scale, size, buffers: Vec::new(), front: 0, waiting: None, ours: false };
        let built = (0..if card.copies() { 1 } else { 2 }).try_for_each(|_| {
            let buffer = Buffer::new(card, size)?;
            out.buffers.push(buffer);
            Ok(())
        });
        match built.and_then(|()| if at_once { out.show(card) } else { Ok(()) }) {
            Ok(()) => Ok(out),
            Err(e) => {
                out.free(card);
                Err(e)
            }
        }
    }

    /// Puts the front buffer on the monitor, at the start and whenever we come back in front.
    pub fn show(&mut self, card: &Card) -> io::Result<()> {
        for b in &mut self.buffers {
            b.old = Damage::default();
            b.old.add(self.size);
        }
        self.set(card)
    }

    fn set(&mut self, card: &Card) -> io::Result<()> {
        card.neutral(&self.plan);
        self.waiting = None;
        let (fb, plan) = (self.buffers[self.front].fb, &self.plan);
        card.set_crtc(plan.crtc, Some(fb), (0, 0), &[plan.connector], Some(plan.mode))?;
        if !std::mem::replace(&mut self.ours, true) {
            eprintln!(
                "display: {} {}x{} at {}, {}",
                plan.name,
                self.size.w(),
                self.size.h(),
                self.scale,
                card.driver()
            );
        }
        Ok(())
    }

    /// Whether another program shows its own picture on the monitor now.
    pub fn is_taken_over(&self, card: &Card) -> bool {
        let ours: Vec<_> = self.buffers.iter().map(|b| b.fb).collect();
        card.is_taken_over(&self.plan, &ours)
    }

    /// Whether the monitor still has to take over the last picture.
    pub fn is_waiting(&self) -> bool {
        // A lost answer must not freeze the screen.
        self.waiting.is_some_and(|t| t.elapsed() < Duration::from_millis(250))
    }

    /// The monitor shows the new picture now.
    pub fn flipped(&mut self) {
        self.waiting = None;
    }

    /// Notes what changed.
    pub fn stale(&mut self, damage: &Damage) {
        for b in &mut self.buffers {
            b.old.extend(damage);
        }
    }

    /// Draws what changed and shows it.
    pub fn draw<A: App>(
        &mut self,
        card: &Card,
        engine: &mut Engine<A>,
        screen: usize,
        sprite: Option<&Sprite>,
    ) -> io::Result<()> {
        let single = self.buffers.len() == 1;
        let back = if self.ours { (self.front + 1) % self.buffers.len() } else { self.front };
        let buffer = &mut self.buffers[back];
        if buffer.old.is_empty() {
            return Ok(());
        }
        let pitch = buffer.handle.pitch() as usize;
        let damage = std::mem::take(&mut buffer.old);
        for area in damage.rects() {
            let area = area.intersect(&self.size);
            engine.paint(screen, area, |y, x, row| {
                let at = y as usize * pitch + x as usize * 4;
                let to = &mut buffer.map.as_mut()[at..at + row.len() * 4];
                for (to, from) in to.as_chunks_mut().0.iter_mut().zip(row) {
                    *to = from.to_ne_bytes();
                }
                if let Some(s) = sprite {
                    s.over(y, x, to);
                }
            });
        }
        if !self.ours {
            self.set(card)
        } else if single {
            let clip = |r: &Px| ClipRect::new(r.x0 as u16, r.y0 as u16, r.x1 as u16, r.y1 as u16);
            let clips: Vec<_> = damage.rects().iter().map(|r| clip(&r.intersect(&self.size))).collect();
            match card.dirty_framebuffer(buffer.fb, &clips) {
                // Drivers that scan the buffer out directly have nothing to do.
                Err(e) if e.raw_os_error() == Some(rustix::io::Errno::NOSYS.raw_os_error()) => Ok(()),
                other => other,
            }
        } else {
            let done = card.page_flip(self.plan.crtc, buffer.fb, PageFlipFlags::EVENT, None);
            if let Err(e) = done {
                buffer.old = damage;
                return Err(e);
            }
            self.waiting = Some(Instant::now());
            self.front = back;
            Ok(())
        }
    }

    /// Gives the memory back. The picture stays until somebody shows another one.
    pub fn free(&mut self, card: &Card) {
        for b in self.buffers.drain(..) {
            card.let_go(&self.plan, b.fb);
            let _ = card.destroy_dumb_buffer(b.handle);
        }
    }
}

impl Buffer {
    fn new(card: &Card, size: Px) -> io::Result<Self> {
        let handle = card.create_dumb_buffer((size.w() as u32, size.h() as u32), DrmFourcc::Xrgb8888, 32)?;
        // The mapping only borrows the handle in name. The handle is a few numbers, so a leaked copy per
        // monitor is a fair price for not needing unsafe code.
        let map = card.map_dumb_buffer(Box::leak(Box::new(handle)));
        let fb = card.add_framebuffer(&handle, 24, 32);
        match (map, fb) {
            (Ok(mut map), Ok(fb)) => {
                map.as_mut().fill(0);
                let mut old = Damage::default();
                old.add(size);
                Ok(Self { handle, map, fb, old })
            }
            (map, fb) => {
                drop(map);
                let error = fb.err().unwrap_or_else(|| io::ErrorKind::OutOfMemory.into());
                let _ = card.destroy_dumb_buffer(handle);
                Err(error)
            }
        }
    }
}
