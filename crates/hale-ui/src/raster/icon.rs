//! The few signs Hale's screens need, drawn with a 1.5 line on a 24 grid like the desktop's.

use crate::text::{Mask, Pixels};
use std::{collections::HashMap, rc::Rc};
use swash::zeno::{Cap, Fill, Join, Mask as Raster, Stroke, Transform};

macro_rules! icons {
    ($($(#[$doc:meta])* $name:ident $lines:literal $(solid $solid:literal)?,)*) => {
        /// A small sign.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Icon { $($(#[$doc])* $name,)* }

        impl Icon {
            /// All signs, for the demo.
            pub const ALL: &'static [Icon] = &[$(Icon::$name,)*];

            fn paths(self) -> (&'static str, &'static str) {
                match self { $(Icon::$name => ($lines, concat!($($solid)?)),)* }
            }
        }
    };
}

icons! {
    /// A tick: chosen or done.
    Check "m5 12.5 4.6 4.6L19 7.4",
    /// A cross.
    Close "m7 7 10 10M17 7 7 17",
    /// Points right: opens something, or goes on.
    Right "M9.5 5.5 16 12l-6.5 6.500",
    /// Points left: back.
    Left "M14.500 5.500 8 12l6.500 6.500",
    /// Points down.
    Down "m6.500 9.500 5.500 5.500 5.500-5.500",
    /// The return key.
    Return "M19 6.500v5.500a2 2 0 0 1-2 2H5.500M9.500 10l-4 4 4 4",
    /// Show what is written.
    Eye "M3 12c2.300-4 5.300-6 9-6s6.700 2 9 6c-2.300 4-5.300 6-9 6s-6.700-2-9-6zM14.700 12a2.700 2.700 0 1 1-5.400 0a2.700 2.700 0 1 1 5.400 0",
    /// Hide what is written.
    EyeOff "M3 12c2.300-4 5.300-6 9-6s6.700 2 9 6c-2.300 4-5.300 6-9 6s-6.700-2-9-6zM5 19 19 5",
    /// Capital letters are locked.
    Caps "M12 4.500 5 12h3.500v4h7v-4H19zM8.500 19.500h7",
    /// A keyboard.
    Keyboard "M3 7h18v10.500H3zM6.500 10.300h.1M10.200 10.300h.1M13.900 10.300h.1M17.500 10.300h.1M8 14.300h8",
    /// Wireless network.
    Wifi "M3.200 9.800a12.600 12.600 0 0 1 17.600 0M6.300 13.200a8.200 8.200 0 0 1 11.400 0M9.400 16.500a3.800 3.800 0 0 1 5.200 0" solid "M12.900 19.300a.9.9 0 1 1-1.800 0a.9.9 0 1 1 1.800 0z",
    /// A cable.
    Wired "M9.500 4h5v4.500h-5zM4 15.500h5V20H4zM15 15.500h5V20h-5zM12 8.500V12M6.500 15.500V12h11v3.500",
    /// A disk.
    Disk "M4 14.500h16v4.500H4zM4 14.500l2.500-9h11l2.500 9M16.500 16.800h.8",
    /// A padlock.
    Lock "M6 11h12v8.500H6zM8.500 11V8a3.500 3.500 0 0 1 7 0v3",
    /// Turn the computer off.
    Power "M12 4v7.500M7.500 7a7 7 0 1 0 9 0",
    /// Start again.
    Restart "M18.500 9.500A7 7 0 1 0 19 13M19 5v4.500h-4.500",
    /// The world: language, region.
    World "M20.400 12a8.400 8.400 0 1 1-16.800 0a8.400 8.400 0 1 1 16.800 0M3.600 12h16.800M12 3.600c2.400 2.300 3.600 5.100 3.600 8.400s-1.200 6.100-3.600 8.400c-2.400-2.300-3.600-5.100-3.600-8.400s1.200-6.100 3.600-8.400z",
    /// Look for something.
    Search "M16.400 10.600a5.800 5.800 0 1 1-11.600 0a5.800 5.800 0 1 1 11.600 0M15 15l5 5",
    /// A battery.
    Battery "M4.600 7.800h12.400a1.800 1.800 0 0 1 1.800 1.800v4.800a1.800 1.800 0 0 1-1.800 1.800H4.600a1.800 1.800 0 0 1-1.800-1.800V9.600a1.800 1.800 0 0 1 1.800-1.800zM21.400 10.700v2.600" solid "M5.200 10.200h8.800v3.600H5.200z",
    /// A folder.
    Folder "M3.400 7.200c0-.9.7-1.600 1.600-1.600h4.300l2.100 2.300H19c.9 0 1.600.7 1.600 1.600v7.900c0 .9-.7 1.600-1.600 1.600H5c-.9 0-1.600-.7-1.600-1.600z",
    /// A person.
    Person "M15.700 8.200a3.700 3.700 0 1 1-7.400 0a3.700 3.700 0 1 1 7.400 0M4.500 19.500c.6-3.700 3.300-5.600 7.500-5.600s6.900 1.900 7.500 5.600",
}

pub(crate) struct Icons {
    kept: HashMap<(Icon, u32), Rc<Mask>>,
}

impl Icons {
    pub fn new() -> Self {
        Self { kept: HashMap::new() }
    }

    /// The sign at `size` device pixels; the line keeps the weight it has at 24.
    pub fn get(&mut self, icon: Icon, size: f32, stroke: f32) -> Rc<Mask> {
        let key = (icon, (size * 16.0) as u32 ^ ((stroke * 16.0) as u32) << 16);
        self.kept.entry(key).or_insert_with(|| Rc::new(draw(icon, size, stroke))).clone()
    }
}

fn draw(icon: Icon, size: f32, stroke: f32) -> Mask {
    let side = size.ceil() as u32;
    let (lines, solid) = icon.paths();
    let to = Some(Transform::scale(size / 24.0, size / 24.0));
    let mut line = Stroke::new(stroke * 24.0 / size);
    line.cap(Cap::Round).join(Join::Round);
    let mut cover = vec![0u8; (side * side) as usize];
    Raster::new(lines).style(line).transform(to).size(side, side).render_into(&mut cover, None);
    if !solid.is_empty() {
        let mut more = vec![0u8; cover.len()];
        Raster::new(solid).style(Fill::NonZero).transform(to).size(side, side).render_into(&mut more, None);
        cover.iter_mut().zip(more).for_each(|(a, b)| *a = (*a).max(b));
    }
    Mask { left: 0, top: 0, w: side as i32, h: side as i32, pixels: Pixels::Cover(cover) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sign_draws_something_inside_its_box() {
        for icon in Icon::ALL {
            let m = draw(*icon, 48.0, 3.0);
            let Pixels::Cover(p) = &m.pixels else { panic!() };
            let used = p.iter().filter(|v| **v > 0).count();
            assert!(used > 100 && used < 1500, "{icon:?} covers {used} pixels");
            let edge =
                (0..48).filter(|i| p[*i] > 40 || p[47 * 48 + i] > 40 || p[i * 48] > 40 || p[i * 48 + 47] > 40).count();
            assert_eq!(edge, 0, "{icon:?} is cut off");
        }
    }
}
