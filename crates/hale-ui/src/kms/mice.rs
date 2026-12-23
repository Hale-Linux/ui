//! Mice, touchpads and touchscreens, through libinput: it knows how each of them has to be treated.

use super::{evdev, pointer::Motion};
use input::{
    Event, Libinput, LibinputInterface,
    event::{
        PointerEvent, TouchEvent,
        pointer::{Axis, ButtonState, PointerScrollEvent},
        touch::{TouchEventPosition, TouchEventSlot},
    },
};
use rustix::fs::{Mode, OFlags, open};
use std::{
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::{Path, PathBuf},
};

const BTN_LEFT: u32 = 0x110;

struct Open;

impl LibinputInterface for Open {
    fn open_restricted(&mut self, path: &Path, flags: i32) -> Result<OwnedFd, i32> {
        let flags = OFlags::from_bits_truncate(flags as u32) | OFlags::CLOEXEC;
        open(path, flags, Mode::empty()).map_err(|e| -e.raw_os_error())
    }

    fn close_restricted(&mut self, fd: OwnedFd) {
        drop(fd);
    }
}

pub(super) struct Mice {
    context: Libinput,
    devices: Vec<(PathBuf, input::Device)>,
}

impl Mice {
    pub fn new() -> Self {
        Self { context: Libinput::new_from_path(Open), devices: Vec::new() }
    }

    /// Opens a device. False when it is no pointer, or when udev has not looked at it yet: try again then.
    pub fn add(&mut self, path: &Path) -> bool {
        if self.devices.iter().any(|d| d.0 == path) || !evdev::Device::open(path).is_ok_and(|d| d.is_pointer()) {
            return true;
        }
        let Some(mut device) = path.to_str().and_then(|p| self.context.path_add_device(p)) else { return false };
        if device.config_tap_finger_count() > 0 {
            let _ = device.config_tap_set_enabled(true);
        }
        self.devices.push((path.to_owned(), device));
        true
    }

    pub fn remove(&mut self, path: &Path) {
        if let Some(i) = self.devices.iter().position(|d| d.0 == path) {
            self.context.path_remove_device(self.devices.remove(i).1);
        }
    }

    pub fn close_all(&mut self) {
        while let Some((_, device)) = self.devices.pop() {
            self.context.path_remove_device(device);
        }
        let _ = self.context.dispatch();
        self.context.by_ref().for_each(drop);
    }

    pub fn read(&mut self, out: &mut Vec<Motion>) {
        if self.context.dispatch().is_err() {
            return;
        }
        // libinput gives whole numbers, so positions are asked for on a very wide screen.
        const WIDE: u32 = 1 << 16;
        let part = |x: f64, y: f64| (x as f32 / WIDE as f32, y as f32 / WIDE as f32);
        for event in self.context.by_ref() {
            let motion = match event {
                Event::Pointer(PointerEvent::Motion(e)) => Motion::By(e.dx() as f32, e.dy() as f32),
                Event::Pointer(PointerEvent::MotionAbsolute(e)) => {
                    let (x, y) = part(e.absolute_x_transformed(WIDE), e.absolute_y_transformed(WIDE));
                    Motion::To(x, y)
                }
                Event::Pointer(PointerEvent::Button(e)) if e.button() == BTN_LEFT => {
                    Motion::Button(e.button_state() == ButtonState::Pressed)
                }
                // One click of a wheel is 120; it moves three lines of text.
                Event::Pointer(PointerEvent::ScrollWheel(e)) => {
                    Motion::Scroll(e.scroll_value_v120(Axis::Vertical) as f32 / 120.0 * 60.0)
                }
                Event::Pointer(PointerEvent::ScrollFinger(e)) if e.has_axis(Axis::Vertical) => {
                    Motion::Scroll(e.scroll_value(Axis::Vertical) as f32)
                }
                Event::Pointer(PointerEvent::ScrollContinuous(e)) if e.has_axis(Axis::Vertical) => {
                    Motion::Scroll(e.scroll_value(Axis::Vertical) as f32)
                }
                Event::Touch(TouchEvent::Down(e)) if e.seat_slot() == 0 => {
                    out.push(Motion::Touch(Some(part(e.x_transformed(WIDE), e.y_transformed(WIDE)))));
                    Motion::Button(true)
                }
                Event::Touch(TouchEvent::Motion(e)) if e.seat_slot() == 0 => {
                    Motion::Touch(Some(part(e.x_transformed(WIDE), e.y_transformed(WIDE))))
                }
                Event::Touch(TouchEvent::Up(e)) if e.seat_slot() == 0 => Motion::Touch(None),
                _ => continue,
            };
            out.push(motion);
        }
    }
}

impl AsFd for Mice {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.context.as_fd()
    }
}
