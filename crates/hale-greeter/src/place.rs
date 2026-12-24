//! Where the ring and the line are, and how they get from the boot screen to the login and back.
//!
//! The boot screen (repository `boot`, `internal/splash`) ends with a closed ring on a short line, a
//! little above the middle. The login screen begins with exactly that picture and moves from there; when
//! the desktop starts, or the computer goes off, it returns to it.

use hale_ui::{Color, Env, Picture, dithered, night_edges, tokens};

/// The ring and the line, in logical units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Left edge, upper edge and diameter of the ring, and the weight of its line.
    pub ring: [f32; 4],
    /// Left edge, upper edge, width and height of the line.
    pub line: [f32; 4],
    /// 0: the line fades out at both ends. 1: it starts under the ring and fades to the right.
    pub login: f32,
}

/// How large the boot screen draws on a screen this many pixels high.
fn factor(height: f32) -> f32 {
    match height {
        h if h < 880.0 => 0.8,
        h if h < 1330.0 => 1.0,
        h if h < 1700.0 => 1.4,
        _ => 2.0,
    }
}

impl Place {
    /// The last picture of the boot screen.
    pub fn boot(width: f32, height: f32, scale: f32) -> Self {
        let (w, h) = ((width * scale).round(), (height * scale).round());
        let f = factor(h);
        let ring = ((120.0 * f).round() / 2.0).floor() * 2.0 + 1.0;
        let ground = (h * 0.47).floor() + (ring / 2.0).floor() + 1.0;
        let middle = (w / 2.0).floor();
        let long = (460.0 * f).round();
        let px = |v: [f32; 4]| v.map(|v| v / scale);
        Self {
            ring: px([middle - (ring / 2.0).floor(), ground - ring, ring, 3.0 * f]),
            line: px([(middle - long / 2.0 + 0.5).floor(), ground, long, (2.0 * f).round().max(2.0)]),
            login: 0.0,
        }
    }

    /// The sign of Hale with which the start screen of the desktop begins (repository `theme`,
    /// `splash/Splash.qml`): in a square of 64 the ring is 46 wide with a line of 5, and the line below it
    /// 62 long and 5 thick. Plasma measures in logical units, and so does this.
    pub fn sign(width: f32, height: f32) -> Self {
        let size = match height {
            h if h < 880.0 => 97.0f32,
            h if h < 1330.0 => 121.0,
            h if h < 1700.0 => 169.0,
            _ => 241.0,
        };
        let unit = size / 46.0;
        let ground = (height * 0.47).floor() + (size / 2.0).floor() + 1.0;
        let long = (62.0 * unit).round();
        Self {
            ring: [((width - size) / 2.0).round(), ground - size, size, 5.0 * unit],
            // An anchor of Qt Quick puts the odd pixel at the right.
            line: [((width - long) / 2.0).floor(), ground, long, (5.0 * unit).round()],
            login: 0.0,
        }
    }

    /// The login: the same place as on the lock screen of the desktop.
    pub fn login(width: f32, height: f32) -> Self {
        let roomy = is_roomy(height);
        let (ring, long) = if roomy { (64.0, 560.0f32) } else { (56.0, 460.0) };
        let long = long.min(width - 48.0);
        let ground = (height * 5.0 / 6.0).min(height - 168.0).round();
        let left = ((width - long) / 2.0).round();
        let weight = 2.0 + (ring - 32.0) * 3.0 / 408.0;
        Self {
            ring: [left, ground - ring, ring, weight],
            line: [left + ring / 2.0, ground - 2.0, long - ring / 2.0, 2.0],
            login: 1.0,
        }
    }

    /// Somewhere between two places: 0 is this one, 1 the other.
    pub fn towards(self, other: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let all = |a: [f32; 4], b: [f32; 4]| std::array::from_fn(|i| mix(a[i], b[i]));
        Self { ring: all(self.ring, other.ring), line: all(self.line, other.line), login: mix(self.login, other.login) }
    }

    /// The colours along the line.
    pub fn stops(&self, ink: Color) -> Vec<(f32, Color)> {
        const STEPS: u8 = 16;
        let soft = |x: f32| {
            let x = x.clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        };
        let boot = |x: f32| 0.92 * soft((1.0 - (2.0 * x - 1.0).abs()) / 0.6);
        let login = |x: f32| if x < 0.34 { 0.92 - 0.5 * x / 0.34 } else { 0.42 - 0.2 * (x - 0.34) / 0.66 };
        let at = |i: u8| f32::from(i) / f32::from(STEPS);
        (0..=STEPS).map(|i| (at(i), ink.fade(boot(at(i)) * (1.0 - self.login) + login(at(i)) * self.login))).collect()
    }
}

/// Whether there is room for the large clock.
pub fn is_roomy(height: f32) -> bool {
    height >= 860.0
}

/// What is behind the ring at the end of the boot: an even sky and a weak glow around the ring.
pub fn boot_sky(env: &Env) -> Picture {
    let px = |v: f32| (v * env.scale).round();
    let (width, height) = (px(env.width) as u32, px(env.height) as u32);
    let [left, top, ring, _] = Place::boot(env.width, env.height, env.scale).ring.map(|v| v * env.scale);
    let (cx, cy, r) = (left + ring / 2.0, top + ring / 2.0, ring / 2.0);
    // The glow of the theme is a picture of twice the box that holds the ring.
    let edge = ring + 2.0 * (9.0 * factor(height as f32)).round() + 0.5;
    let [warm, cool] = [tokens::SKY_WARM_EDGE, tokens::SKY_COOL_GLOW].map(|c| [c.r, c.g, c.b].map(f32::from));
    let [upper, lower] = night_edges();
    Picture::painted(width, height, move |x, y, row| {
        let share = y as f32 / (height.max(2) - 1) as f32;
        let ground: [f32; 3] = std::array::from_fn(|i| upper[i] + (lower[i] - upper[i]) * share);
        let dy = y as f32 + 0.5 - cy;
        for (i, p) in row.iter_mut().enumerate() {
            let at = (x as usize + i) as f32 + 0.5;
            let dx = at - cx;
            let mut color = ground;
            if dx.abs() < edge && dy.abs() < edge {
                let (light, share) = glow(dx, dy, r, edge);
                for (i, c) in color.iter_mut().enumerate() {
                    let tint = cool[i] + (warm[i] - cool[i]) * share;
                    *c += (tint - *c) * light;
                }
            }
            *p = dithered(color, x as usize + i, y as usize);
        }
    })
}

/// How strong the glow is at a distance from the middle of the ring, and how warm; the formula of the
/// theme's picture.
fn glow(dx: f32, dy: f32, r: f32, edge: f32) -> (f32, f32) {
    let d = dx.hypot(dy);
    let far = d - r;
    if far <= -0.25 * r || d >= edge {
        return (0.0, 0.0);
    }
    let lit = 0.5 + 0.5 * (dy.atan2(dx) + 125f32.to_radians()).cos();
    let x = ((edge - d) / (0.6 * edge)).clamp(0.0, 1.0);
    let mut light = 0.16 * (0.3 + 0.7 * lit) * (-far.abs() / (0.2 * r)).exp() * x * x * (3.0 - 2.0 * x);
    if far < 0.0 {
        light *= (far / (0.05 * r)).exp();
    }
    (light, (-far.max(0.0) / (0.12 * r)).exp())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_begins_where_the_boot_screen_ends() {
        // The numbers of hale.script for 1366x768, 1920x1080, 2560x1440 and 3840x2160.
        for (w, h, scale, ring, left, ground, line, thick) in [
            (1366.0, 768.0, 1.0, 97.0, 635.0, 409.0, 368.0, 2.0),
            (1920.0, 1080.0, 1.0, 121.0, 900.0, 568.0, 460.0, 2.0),
            (2048.0, 1152.0, 1.25, 169.0, 1196.0, 761.0, 644.0, 3.0),
            (1920.0, 1080.0, 2.0, 241.0, 1800.0, 1136.0, 920.0, 4.0),
        ] {
            let p = Place::boot(w, h, scale);
            let px = |v: f32| v * scale;
            assert!((px(p.ring[2]) - ring).abs() < 0.01 && (px(p.ring[0]) - left).abs() < 0.01, "{w}: {p:?}");
            assert!(
                (px(p.ring[1]) - (ground - ring)).abs() < 0.01 && (px(p.line[1]) - ground).abs() < 0.01,
                "{w}: {p:?}"
            );
            assert!((px(p.line[2]) - line).abs() < 0.01 && (px(p.line[3]) - thick).abs() < 0.01, "{w}: {p:?}");
            assert!((px(p.line[0]) - ((w * scale - line) / 2.0).floor()).abs() < 0.6, "{w}: {p:?}");
        }
    }

    #[test]
    fn it_ends_where_the_start_screen_begins() {
        // The numbers of Splash.qml.
        for (w, h, ring, left, ground, long, thick) in [
            (1366.0, 768.0, 97.0, 635.0, 409.0, 131.0, 11.0),
            (1920.0, 1080.0, 121.0, 900.0, 568.0, 163.0, 13.0),
            (2560.0, 1440.0, 169.0, 1196.0, 761.0, 228.0, 18.0),
        ] {
            let p = Place::sign(w, h);
            assert_eq!((p.ring[2], p.ring[0], p.line[1], p.line[2], p.line[3]), (ring, left, ground, long, thick));
            assert_eq!(p.ring[1] + p.ring[2], ground);
            assert!((p.ring[3] - ring * 5.0 / 46.0).abs() < 0.01);
        }
    }

    #[test]
    fn the_login_stands_where_the_lock_screen_does() {
        let p = Place::login(1920.0, 1080.0);
        assert_eq!((p.ring[0], p.ring[1] + p.ring[2], p.ring[2]), (680.0, 900.0, 64.0));
        assert_eq!((p.line[0], p.line[0] + p.line[2]), (712.0, 1240.0));
        let p = Place::login(1366.0, 768.0);
        assert_eq!((p.ring[0], p.ring[1] + p.ring[2], p.ring[2]), (453.0, 600.0, 56.0));
        let half = Place::boot(1366.0, 768.0, 1.0).towards(p, 1.0);
        assert_eq!(half, p);
    }
}
