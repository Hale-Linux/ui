//! What a program is on the desktop, a window or an overlay, and making it.

use super::{Surface, client::Client, client::Ours, failed};
use smithay_client_toolkit::{
    compositor::{CompositorState, Region},
    shell::{
        WaylandSurface,
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerSurface},
        xdg::{
            XdgShell,
            window::{Window, WindowDecorations},
        },
    },
};
use std::io;
use wayland_client::{QueueHandle, globals::GlobalList, protocol::wl_surface::WlSurface};
use wayland_protocols::wp::{
    fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
    viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
};

/// What the surface is on the desktop. Dropping it closes it.
pub(super) enum Shell {
    /// With the size it wants, and the region that says that nothing shines through.
    Window {
        _window: Window,
        size: (u32, u32),
        solid: Option<Region>,
    },
    Overlay {
        layer: LayerSurface,
    },
}

impl Shell {
    /// Asks for the keyboard anew. KWin hands it to every window that opens, also below an overlay that wants
    /// it for itself, and back only to an overlay that begins to want it.
    pub fn ask_for_keyboard(&self) {
        if let Shell::Overlay { layer } = self {
            for wish in [KeyboardInteractivity::None, KeyboardInteractivity::Exclusive] {
                layer.set_keyboard_interactivity(wish);
                layer.commit();
            }
        }
    }
}

/// Asks the desktop for a surface.
pub(super) fn open(
    globals: &GlobalList,
    wanted: &Surface,
    q: &QueueHandle<Client>,
) -> io::Result<(Shell, WlSurface, Option<WpViewport>)> {
    let compositor = CompositorState::bind(globals, q).map_err(failed)?;
    let wl = compositor.create_surface(q);
    let shell = match wanted {
        Surface::Window { title, app_id, size, smallest } => {
            let xdg = XdgShell::bind(globals, q).map_err(failed)?;
            let window = xdg.create_window(wl.clone(), WindowDecorations::RequestServer, q);
            window.set_title(title);
            window.set_app_id(app_id);
            window.set_min_size(Some(*smallest));
            window.commit();
            Shell::Window { _window: window, size: *size, solid: Region::new(&compositor).ok() }
        }
        Surface::Overlay { name } => {
            let layers = LayerShell::bind(globals, q).map_err(failed)?;
            let layer = layers.create_layer_surface(q, wl.clone(), Layer::Overlay, Some(name), None);
            layer.set_anchor(Anchor::all());
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            layer.commit();
            Shell::Overlay { layer }
        }
    };
    let viewports: Option<WpViewporter> = globals.bind(q, 1..=1, Ours).ok();
    let fractions: Option<WpFractionalScaleManagerV1> = globals.bind(q, 1..=1, Ours).ok();
    // Without the first of the two the second is of no use.
    let viewport = fractions.and_then(|f| {
        let v = viewports?;
        f.get_fractional_scale(&wl, q, Ours);
        Some(v.get_viewport(&wl, q, Ours))
    });
    Ok((shell, wl, viewport))
}
