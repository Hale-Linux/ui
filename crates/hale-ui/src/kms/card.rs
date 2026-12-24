//! A display device: which monitors hang on it, and how each of them is driven.

use super::{
    access::{Access, Handle},
    sys,
};
use drm::{
    ClientCapability, Device as _, DriverCapability,
    control::{
        Device as _, Mode, ModeTypeFlags, PlaneType, ResourceHandle, connector, crtc, framebuffer, plane, property,
    },
};
use rustix::{fs::OFlags, ioctl::Opcode};
use std::{
    collections::HashSet,
    fs, io,
    os::fd::{AsFd, BorrowedFd},
    path::{Path, PathBuf},
};

/// Drivers that keep their own copy of the picture and send it on: they want to know what changed, and
/// a second buffer would only cost memory.
const COPYING: [&str; 15] = [
    "simpledrm",
    "efidrm",
    "vesadrm",
    "ofdrm",
    "virtio_gpu",
    "bochs-drm",
    "cirrus",
    "cirrus-qemu",
    "ast",
    "mgag200",
    "hyperv_drm",
    "vboxvideo",
    "qxl",
    "udl",
    "gud",
];

/// DRM_IOCTL_MODE_CLOSEFB, since Linux 6.8.
const MODE_CLOSEFB: Opcode = 0xC008_64D0;

#[repr(C)]
struct CloseFb {
    fb: u32,
    pad: u32,
}

pub(super) struct Card {
    fd: Handle,
    path: PathBuf,
    driver: String,
}

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.fd.as_fd()
    }
}

impl drm::Device for Card {}
impl drm::control::Device for Card {}

/// A monitor and the way to it.
#[derive(Clone, Debug)]
pub(super) struct Plan {
    pub connector: connector::Handle,
    pub crtc: crtc::Handle,
    pub mode: Mode,
    pub mm: Option<(u32, u32)>,
    pub name: String,
    /// The monitor is on in this mode already, so a new picture does not make it go black.
    pub running: bool,
}

impl PartialEq for Plan {
    fn eq(&self, o: &Self) -> bool {
        self.connector == o.connector && self.mode.size() == o.mode.size() && self.mode.vrefresh() == o.mode.vrefresh()
    }
}

impl Plan {
    /// The panel that is part of the computer comes first.
    fn rank(&self) -> (u8, &str) {
        (u8::from(!["eDP", "LVDS", "DSI"].iter().any(|k| self.name.starts_with(k))), &self.name)
    }
}

impl Card {
    /// The devices that can show pictures at all.
    pub fn all(access: &Access) -> Vec<Self> {
        let mut paths: Vec<_> = fs::read_dir("/dev/dri")
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("card"))
            .map(|e| e.path())
            .collect();
        paths.sort();
        paths.iter().filter_map(|p| Self::open(access, p).ok()).collect()
    }

    fn open(access: &Access, path: &Path) -> io::Result<Self> {
        let fd = access.open(path, OFlags::RDWR | OFlags::NONBLOCK)?;
        let mut card = Self { fd, path: path.to_owned(), driver: String::new() };
        card.driver = card.get_driver()?.name().to_string_lossy().into_owned();
        if card.get_driver_capability(DriverCapability::DumbBuffer)? == 0 || card.resource_handles()?.crtcs().is_empty()
        {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let _ = card.set_client_capability(ClientCapability::UniversalPlanes, true);
        Ok(card)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn driver(&self) -> &str {
        &self.driver
    }

    /// Whether telling the driver what changed is better than flipping between two buffers.
    pub fn copies(&self) -> bool {
        COPYING.contains(&self.driver.as_str())
    }

    /// Becomes the one program that may change what is shown.
    pub fn take(&self) -> io::Result<()> {
        // The seat manager does it for us, whenever our session is in front.
        if self.fd.is_lent() { Ok(()) } else { self.acquire_master_lock() }
    }

    pub fn leave(&self) {
        if !self.fd.is_lent() {
            let _ = self.release_master_lock();
        }
    }

    /// Whether another program draws on this monitor now, or nobody does.
    pub fn is_taken_over(&self, plan: &Plan, ours: &[framebuffer::Handle]) -> bool {
        self.get_crtc(plan.crtc).map_or(true, |c| c.framebuffer().is_none_or(|fb| !ours.contains(&fb)))
    }

    /// Forgets a picture but leaves it on its monitor: the next program draws over it, and the monitor
    /// does not go black in between. When there is no monitor any more, its output is switched off.
    pub fn let_go(&self, plan: &Plan, fb: framebuffer::Handle) {
        let shown = self.get_connector(plan.connector, false).is_ok_and(|c| c.state() == connector::State::Connected);
        let mut close = CloseFb { fb: fb.into(), pad: 0 };
        // SAFETY: the call reads a `drm_mode_closefb`, which `CloseFb` mirrors.
        if !shown || unsafe { sys::value(&self.fd, MODE_CLOSEFB, &mut close) }.is_err() {
            let _ = self.destroy_framebuffer(fb);
        }
    }

    /// Finds a mode and a way for every connected monitor. With `keep`, a monitor that already runs
    /// stays in the mode it has, so that it does not go black.
    pub fn plans(&self, keep: bool) -> io::Result<Vec<Plan>> {
        let all = self.resource_handles()?;
        let mut used = HashSet::new();
        let mut found = Vec::new();
        for handle in all.connectors() {
            let Ok(info) = self.get_connector(*handle, true) else { continue };
            if info.state() != connector::State::Connected || info.modes().is_empty() {
                continue;
            }
            let current = info.current_encoder().and_then(|e| self.get_encoder(e).ok()).and_then(|e| e.crtc());
            let running = current.and_then(|c| self.get_crtc(c).ok()).and_then(|c| c.mode());
            let kept = running.filter(|m| keep && info.modes().iter().any(|k| k.size() == m.size()));
            let Some(mode) = kept.or_else(|| best(info.modes())) else { continue };
            let ways = info.encoders().iter().filter_map(|e| self.get_encoder(*e).ok());
            let ways = ways.flat_map(|e| all.filter_crtcs(e.possible_crtcs()));
            let Some(crtc) = current.into_iter().chain(ways).find(|c| !used.contains(c)) else { continue };
            used.insert(crtc);
            let name = format!("{}-{}", info.interface().as_str(), info.interface_id());
            let running = running.is_some_and(|m| same(&m, &mode)) && current == Some(crtc);
            found.push(Plan { connector: *handle, crtc, mode, mm: info.size(), name, running });
        }
        found.sort_by(|a, b| a.rank().cmp(&b.rank()));
        Ok(found)
    }

    /// Undoes what the desktop had set on the way to this monitor: night colours, HDR, overlays, the
    /// hardware pointer.
    pub fn neutral(&self, plan: &Plan) {
        for (name, value) in [("CTM", 0), ("GAMMA_LUT", 0), ("DEGAMMA_LUT", 0), ("VRR_ENABLED", 0)] {
            self.set(plan.crtc, name, value);
        }
        for (name, value) in [("HDR_OUTPUT_METADATA", 0), ("Colorspace", 0)] {
            self.set(plan.connector, name, value);
        }
        for handle in self.plane_handles().unwrap_or_default() {
            let Ok(info) = self.get_plane(handle) else { continue };
            if info.crtc() != Some(plan.crtc) {
                continue;
            }
            if self.kind(handle) == Some(PlaneType::Primary) {
                for (name, value) in [("rotation", 1), ("alpha", 0xffff), ("COLOR_PIPELINE", 0)] {
                    self.set(handle, name, value);
                }
            } else {
                let _ = self.set_plane(handle, plan.crtc, None, 0, (0, 0, 0, 0), (0, 0, 0, 0));
            }
        }
    }

    /// Switches a monitor off to save power, or on again.
    pub fn power(&self, plan: &Plan, on: bool) {
        self.set(plan.connector, "DPMS", if on { 0 } else { 3 });
    }

    fn property<T: ResourceHandle>(&self, of: T, name: &str) -> Option<(property::Handle, u64)> {
        let set = self.get_properties(of).ok()?;
        let (handles, values) = set.as_props_and_values();
        let named = |h: &property::Handle| self.get_property(*h).is_ok_and(|i| i.name().to_bytes() == name.as_bytes());
        handles.iter().zip(values).find(|(h, _)| named(h)).map(|(h, v)| (*h, *v))
    }

    fn set<T: ResourceHandle>(&self, of: T, name: &str, value: u64) {
        if let Some((handle, _)) = self.property(of, name).filter(|p| p.1 != value || name == "DPMS") {
            let _ = self.set_property(of, handle, value);
        }
    }

    fn kind(&self, plane: plane::Handle) -> Option<PlaneType> {
        match self.property(plane, "type")?.1 {
            0 => Some(PlaneType::Overlay),
            1 => Some(PlaneType::Primary),
            2 => Some(PlaneType::Cursor),
            _ => None,
        }
    }
}

/// Whether a monitor does not notice a change from one mode to the other.
fn same(a: &Mode, b: &Mode) -> bool {
    (a.clock(), a.size(), a.hsync(), a.vsync()) == (b.clock(), b.size(), b.hsync(), b.vsync())
}

/// The mode the monitor asks for, or its largest and fastest one.
fn best(modes: &[Mode]) -> Option<Mode> {
    let area = |m: &Mode| u32::from(m.size().0) * u32::from(m.size().1);
    let asked = modes.iter().filter(|m| m.mode_type().contains(ModeTypeFlags::PREFERRED));
    // A 60 Hz panel with a faster variant of the same size: the calmer one, it needs less power.
    asked.max_by_key(|m| area(m)).or_else(|| modes.iter().max_by_key(|m| (area(m), m.vrefresh().min(60)))).copied()
}

/// How large things should be on a monitor, from its pixels and its size in millimetres.
pub(super) fn scale(width: u32, height: u32, mm: Option<(u32, u32)>) -> f32 {
    const STEPS: [f32; 4] = [1.0, 1.25, 1.5, 2.0];
    // Some monitors only tell their proportions: 16 by 9.
    let honest =
        |(w, h): &(u32, u32)| *w > 60 && *h > 40 && !(matches!(w, 160 | 1600) && matches!(h, 90 | 100 | 900 | 1000));
    let dense: f32 = match mm.filter(honest).map(|(w, _)| width as f32 / (w as f32 / 25.4)) {
        Some(dpi) if dpi >= 180.0 => 2.0,
        Some(dpi) if dpi >= 145.0 => 1.5,
        Some(dpi) if dpi >= 115.0 => 1.25,
        _ => 1.0,
    };
    let (w, h) = (width as f32, height as f32);
    let large = STEPS.into_iter().filter(|s| w / s >= 1920.0 && h / s >= 1080.0).fold(1.0, f32::max);
    // Never so large that a page no longer fits.
    STEPS
        .into_iter()
        .filter(|s| *s == 1.0 || (*s <= dense.max(large) && w / s >= 1360.0 && h / s >= 765.0))
        .fold(1.0, f32::max)
}

#[cfg(test)]
mod tests {
    use super::scale;

    #[test]
    fn things_are_as_large_as_the_monitor_needs() {
        // Laptops: 15.6 and 14 inch full HD, 14 inch 2880x1800, 13.3 inch 2560x1600, 11.6 inch 1366x768.
        assert_eq!(scale(1920, 1080, Some((344, 194))), 1.25);
        assert_eq!(scale(1920, 1080, Some((309, 174))), 1.25);
        assert_eq!(scale(2880, 1800, Some((302, 189))), 2.0);
        assert_eq!(scale(2560, 1600, Some((286, 179))), 1.5);
        assert_eq!(scale(1366, 768, Some((256, 144))), 1.0);
        // Monitors: 24 inch full HD, 27 inch QHD, 27 inch 4K, a television, one that does not know.
        assert_eq!(scale(1920, 1080, Some((527, 296))), 1.0);
        assert_eq!(scale(2560, 1440, Some((597, 336))), 1.25);
        assert_eq!(scale(3840, 2160, Some((597, 336))), 2.0);
        assert_eq!(scale(3840, 2160, Some((1210, 680))), 2.0);
        assert_eq!(scale(1920, 1080, Some((160, 90))), 1.0);
        assert_eq!(scale(1280, 800, None), 1.0);
    }
}
