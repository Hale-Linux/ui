//! Our side of the conversation with the desktop: it collects what the engine has to know.

use super::{Surface, failed, surface::Canvas};
use crate::{
    input::{Event, Key, Mods, Press},
    keysym::{code, short, typed},
};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_registry,
    dispatch2::Dispatch2,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::{KeyEvent, KeyboardHandler, Keymap, Keysym, Modifiers, RawModifiers, RepeatInfo},
        pointer::{PointerEvent, PointerEventKind, PointerHandler, cursor_shape::CursorShapeManager},
        touch::TouchHandler,
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
        },
        xdg::{
            XdgShell,
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{Shm, ShmHandler},
};
use std::io;
use wayland_client::{
    Connection, EventQueue, Proxy, QueueHandle,
    globals::registry_queue_init,
    protocol::{
        wl_keyboard::WlKeyboard, wl_output, wl_output::WlOutput, wl_pointer::WlPointer, wl_seat::WlSeat,
        wl_surface::WlSurface, wl_touch::WlTouch,
    },
};
use wayland_protocols::wp::{
    cursor_shape::v1::client::wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
        wp_fractional_scale_v1::{self, WpFractionalScaleV1},
    },
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

const BTN_LEFT: u32 = 0x110;

/// Marks the objects of the protocols that the client toolkit has no handler for.
struct Ours;

/// What the surface is on the desktop. Dropping it would close it.
enum Shell {
    /// With the size it wants, and the region that says that nothing shines through.
    Window {
        _window: Window,
        size: (u32, u32),
        solid: Option<Region>,
    },
    Overlay {
        _layer: LayerSurface,
    },
}

pub(super) struct Client {
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    shm: Shm,
    shell: Shell,
    pub surface: Canvas,
    pub events: Vec<Event>,
    pub closed: bool,
    keyboard: Option<WlKeyboard>,
    pointer: Option<(WlPointer, Option<WpCursorShapeDeviceV1>)>,
    touch: Option<WlTouch>,
    shapes: Option<CursorShapeManager>,
    mods: Mods,
    caps: bool,
    layouts: Vec<String>,
    layout: u32,
    /// Keys that are held, to let go of them when the focus leaves.
    down: Vec<KeyEvent>,
    delay: Option<(f64, f64)>,
    /// The key that repeats, and when it does so next. Not known yet: 0.
    repeat: Option<(KeyEvent, f64)>,
}

impl Client {
    pub fn connect(wanted: &Surface) -> io::Result<(Self, EventQueue<Self>)> {
        let connection = Connection::connect_to_env().map_err(failed)?;
        let (globals, queue) = registry_queue_init::<Self>(&connection).map_err(failed)?;
        let q = queue.handle();
        let compositor = CompositorState::bind(&globals, &q).map_err(failed)?;
        let shm = Shm::bind(&globals, &q).map_err(failed)?;
        let wl = compositor.create_surface(&q);
        let shell = match wanted {
            Surface::Window { title, app_id, size, smallest } => {
                let xdg = XdgShell::bind(&globals, &q).map_err(failed)?;
                let window = xdg.create_window(wl.clone(), WindowDecorations::RequestServer, &q);
                window.set_title(title);
                window.set_app_id(app_id);
                window.set_min_size(Some(*smallest));
                window.commit();
                Shell::Window { _window: window, size: *size, solid: Region::new(&compositor).ok() }
            }
            Surface::Overlay { name } => {
                let layers = LayerShell::bind(&globals, &q).map_err(failed)?;
                let layer = layers.create_layer_surface(&q, wl.clone(), Layer::Overlay, Some(name), None);
                layer.set_anchor(Anchor::all());
                layer.set_exclusive_zone(-1);
                layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
                layer.commit();
                Shell::Overlay { _layer: layer }
            }
        };
        let viewports: Option<WpViewporter> = globals.bind(&q, 1..=1, Ours).ok();
        let fractions: Option<WpFractionalScaleManagerV1> = globals.bind(&q, 1..=1, Ours).ok();
        // Without the first of the two the second is of no use.
        let viewport = fractions.and_then(|f| {
            let v = viewports?;
            f.get_fractional_scale(&wl, &q, Ours);
            Some(v.get_viewport(&wl, &q, Ours))
        });
        let client = Self {
            registry: RegistryState::new(&globals),
            seats: SeatState::new(&globals, &q),
            outputs: OutputState::new(&globals, &q),
            surface: Canvas::new(wl, viewport, &shm)?,
            shm,
            shell,
            events: Vec::new(),
            closed: false,
            keyboard: None,
            pointer: None,
            touch: None,
            shapes: CursorShapeManager::bind(&globals, &q).ok(),
            mods: Mods::default(),
            caps: false,
            layouts: Vec::new(),
            layout: 0,
            down: Vec::new(),
            delay: None,
            repeat: None,
        };
        Ok((client, queue))
    }

    fn key(&mut self, event: &KeyEvent, press: Press) {
        let mods = self.mods;
        let plain = press != Press::Up && !mods.ctrl && !mods.alt && !mods.logo;
        let text = if plain { typed(event.utf8.clone()) } else { None };
        self.events.push(Event::Key(Key { code: code(event.keysym), text, mods, press }));
    }

    fn let_go(&mut self) {
        self.repeat = None;
        for key in std::mem::take(&mut self.down) {
            self.key(&key, Press::Up);
        }
    }

    /// When the held key repeats next.
    pub fn repeats_at(&self) -> Option<f64> {
        self.repeat.as_ref().map(|r| r.1)
    }

    /// Repeats the held key when it is time.
    pub fn repeat(&mut self, now: f64) {
        let Some((delay, pause)) = self.delay else { return };
        let Some((key, at)) = self.repeat.take() else { return };
        let next = if at == 0.0 {
            now + delay
        } else if now < at {
            at
        } else {
            self.key(&key, Press::Repeat);
            now + pause
        };
        self.repeat = Some((key, next));
    }

    fn name_layout(&mut self) {
        let name = self.layouts.get(self.layout as usize).cloned().unwrap_or_default();
        self.events.push(Event::Layout(name));
    }

    fn scaled(&mut self, whole: i32) {
        if !self.surface.takes_fractions() {
            self.surface.scaled(whole.max(1) as f32);
        }
    }
}

/// The short names of the layouts in a keymap, from the name of its symbols: `pc_tr(f)_us_2_inet(evdev)`.
fn layouts(keymap: &str) -> Vec<String> {
    let name = keymap.split_once("xkb_symbols \"").and_then(|(_, rest)| rest.split_once('"')).map_or("", |n| n.0);
    let parts: Vec<&str> = name.split(['_', '+', ':']).collect();
    let mut found = Vec::new();
    for (i, part) in parts.iter().enumerate().skip(1) {
        // The first layout has no number, the others are followed by theirs.
        if i == 1 || parts.get(i + 1).is_some_and(|n| n.parse::<u8>().is_ok()) {
            let (layout, variant) = part.split_once('(').unwrap_or((part, ""));
            found.push(short(layout, variant.trim_end_matches(')')));
        }
    }
    found
}

impl KeyboardHandler for Client {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: &WlSurface,
        _: u32,
        _: &[u32],
        _: &[Keysym],
    ) {
        self.name_layout();
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: &WlSurface, _: u32) {
        self.let_go();
    }

    fn press_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.key(&event, Press::Down);
        if !event.keysym.is_modifier_key() {
            self.repeat = Some((event.clone(), 0.0));
        }
        self.down.push(event);
    }

    fn repeat_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.key(&event, Press::Repeat);
    }

    fn release_key(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, _: u32, event: KeyEvent) {
        self.key(&event, Press::Up);
        self.down.retain(|k| k.raw_code != event.raw_code);
        self.repeat.take_if(|r| r.0.raw_code == event.raw_code);
    }

    fn update_modifiers(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlKeyboard,
        _: u32,
        m: Modifiers,
        _: RawModifiers,
        layout: u32,
    ) {
        self.mods = Mods { shift: m.shift, ctrl: m.ctrl, alt: m.alt, logo: m.logo };
        if self.caps != m.caps_lock {
            self.caps = m.caps_lock;
            self.events.push(Event::Caps(self.caps));
        }
        if self.layout != layout {
            self.layout = layout;
            self.name_layout();
        }
    }

    fn update_repeat_info(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, info: RepeatInfo) {
        self.delay = match info {
            RepeatInfo::Repeat { rate, delay } => Some((f64::from(delay), 1000.0 / f64::from(rate.get()))),
            RepeatInfo::Disable => None,
        };
    }

    fn update_keymap(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlKeyboard, keymap: Keymap<'_>) {
        self.layouts = layouts(&keymap.as_string());
        self.name_layout();
    }
}

impl PointerHandler for Client {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlPointer, events: &[PointerEvent]) {
        for e in events.iter().filter(|e| &e.surface == self.surface.wl()) {
            let at = Event::Move { screen: 0, x: e.position.0 as f32, y: e.position.1 as f32 };
            match &e.kind {
                PointerEventKind::Enter { serial } => {
                    if let Some((_, Some(device))) = &self.pointer {
                        device.set_shape(*serial, Shape::Default);
                    }
                    self.events.push(at);
                }
                PointerEventKind::Motion { .. } => self.events.push(at),
                PointerEventKind::Leave { .. } => self.events.push(Event::Leave),
                PointerEventKind::Press { button: BTN_LEFT, .. } => self.events.push(Event::Button(true)),
                PointerEventKind::Release { button: BTN_LEFT, .. } => self.events.push(Event::Button(false)),
                PointerEventKind::Axis { vertical, .. } if vertical.value120 != 0 => {
                    self.events.push(Event::Scroll(vertical.value120 as f32 / 2.0));
                }
                PointerEventKind::Axis { vertical, .. } if vertical.absolute != 0.0 => {
                    self.events.push(Event::Scroll(vertical.absolute as f32));
                }
                _ => {}
            }
        }
    }
}

impl TouchHandler for Client {
    fn down(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlTouch,
        _: u32,
        _: u32,
        _: WlSurface,
        id: i32,
        at: (f64, f64),
    ) {
        if id == 0 {
            self.events.extend([Event::Move { screen: 0, x: at.0 as f32, y: at.1 as f32 }, Event::Button(true)]);
        }
    }

    fn up(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: u32, _: u32, id: i32) {
        if id == 0 {
            self.events.extend([Event::Button(false), Event::Leave]);
        }
    }

    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: u32, id: i32, at: (f64, f64)) {
        if id == 0 {
            self.events.push(Event::Move { screen: 0, x: at.0 as f32, y: at.1 as f32 });
        }
    }

    fn shape(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: i32, _: f64, _: f64) {}

    fn orientation(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch, _: i32, _: f64) {}

    fn cancel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlTouch) {
        self.events.push(Event::Leave);
    }
}

impl WindowHandler for Client {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.closed = true;
    }

    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window, c: WindowConfigure, _: u32) {
        let Shell::Window { size: wanted, solid, .. } = &self.shell else { return };
        let most = c.suggested_bounds.filter(|b| b.0 > 0 && b.1 > 0).unwrap_or((u32::MAX, u32::MAX));
        let size = (
            c.new_size.0.map_or(wanted.0.min(most.0), |w| w.get()),
            c.new_size.1.map_or(wanted.1.min(most.1), |h| h.get()),
        );
        self.surface.configured(size);
        if let Some(solid) = solid {
            solid.add(0, 0, size.0 as i32, size.1 as i32);
            self.surface.wl().set_opaque_region(Some(solid.wl_region()));
        }
    }
}

impl LayerShellHandler for Client {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.closed = true;
    }

    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface, c: LayerSurfaceConfigure, _: u32) {
        if c.new_size.0 > 0 && c.new_size.1 > 0 {
            self.surface.configured(c.new_size);
        }
    }
}

impl CompositorHandler for Client {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, factor: i32) {
        self.scaled(factor);
    }

    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: wl_output::Transform) {}

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: u32) {
        self.surface.shown();
    }

    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}

    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl SeatHandler for Client {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(&mut self, _: &Connection, q: &QueueHandle<Self>, seat: WlSeat, what: Capability) {
        match what {
            Capability::Keyboard if self.keyboard.is_none() => {
                self.keyboard = self.seats.get_keyboard(q, &seat, None).ok()
            }
            Capability::Pointer if self.pointer.is_none() => {
                if let Ok(pointer) = self.seats.get_pointer(q, &seat) {
                    let shape = self.shapes.as_ref().map(|s| s.get_shape_device(&pointer, q));
                    self.pointer = Some((pointer, shape));
                }
            }
            Capability::Touch if self.touch.is_none() => self.touch = self.seats.get_touch(q, &seat).ok(),
            _ => {}
        }
    }

    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat, what: Capability) {
        match what {
            Capability::Keyboard => {
                self.let_go();
                if let Some(k) = self.keyboard.take() {
                    k.release();
                }
            }
            Capability::Pointer => {
                if let Some((pointer, shape)) = self.pointer.take() {
                    shape.iter().for_each(WpCursorShapeDeviceV1::destroy);
                    pointer.release();
                }
            }
            Capability::Touch => {
                if let Some(t) = self.touch.take() {
                    t.release();
                }
            }
            _ => {}
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl OutputHandler for Client {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl ShmHandler for Client {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Client {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }

    registry_handlers![OutputState, SeatState];
}

impl Dispatch2<WpFractionalScaleV1, Client> for Ours {
    fn event(
        &self,
        client: &mut Client,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &Connection,
        _: &QueueHandle<Client>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            // Counted in parts of 120.
            client.surface.scaled(scale as f32 / 120.0);
        }
    }
}

/// These have no events of their own.
macro_rules! silent {
    ($($what:ty),*) => {
        $(impl Dispatch2<$what, Client> for Ours {
            fn event(&self, _: &mut Client, _: &$what, _: <$what as Proxy>::Event, _: &Connection, _: &QueueHandle<Client>) {}
        })*
    };
}

silent!(WpFractionalScaleManagerV1, WpViewporter, WpViewport);
delegate_registry!(Client);
smithay_client_toolkit::delegate_dispatch2!(Client);

#[cfg(test)]
mod tests {
    use super::layouts;

    #[test]
    fn layouts_are_found_in_a_keymap() {
        let map = |name: &str| format!("xkb_keymap {{\nxkb_symbols \"{name}\" {{\n");
        assert_eq!(layouts(&map("pc_tr_us_2_inet(evdev)")), ["TR", "US"]);
        assert_eq!(layouts(&map("pc+tr(f)+inet(evdev)")), ["TR F"]);
        assert_eq!(layouts(&map("pc_de_inet(evdev)_level3(ralt_switch)")), ["DE"]);
        assert!(layouts("nothing").is_empty());
    }
}
