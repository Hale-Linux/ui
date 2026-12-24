use super::*;

fn pixel(p: &Picture, x: u32, y: u32) -> [i32; 3] {
    let mut one = [0];
    p.row(x, y, &mut one);
    let [_, r, g, b] = one[0].to_be_bytes().map(i32::from);
    [r, g, b]
}

#[test]
fn it_is_the_sky_of_the_wallpaper() {
    // Pixels of `Scene{W: 1920, H: 1080, Mood: Night, Ring: true}.Paint()` in the brand repository.
    let sky = night_sky(1920, 1080);
    for (x, y, want) in KNOWN {
        let got = pixel(&sky, x, y);
        let far = got.iter().zip(want).map(|(a, b)| (a - b).abs()).max().unwrap();
        assert!(far <= 2, "{x},{y}: {got:?} instead of {want:?}");
    }
}

const KNOWN: [(u32, u32, [i32; 3]); 17] = [
    (0, 0, [24, 26, 29]),
    (40, 1020, [32, 34, 38]),
    (960, 540, [28, 30, 34]),
    (1180, 700, [36, 38, 41]),
    (1180, 98, [155, 145, 133]),
    (1180, 100, [174, 146, 112]),
    (1180, 104, [36, 36, 37]),
    (812, 224, [168, 153, 136]),
    (818, 230, [34, 35, 36]),
    (800, 212, [49, 48, 48]),
    (579, 700, [132, 118, 102]),
    (581, 700, [61, 52, 43]),
    (1770, 640, [23, 24, 27]),
    (700, 900, [29, 31, 34]),
    (640, 965, [78, 74, 70]),
    (1604, 275, [102, 89, 76]),
    (1919, 1079, [29, 30, 34]),
];

#[test]
fn the_even_sky_is_that_of_the_boot_screen() {
    // Window.SetBackgroundTopColor and …BottomColor in the script of the Plymouth theme.
    let want = [[0.0994, 0.1056, 0.1180], [0.1217, 0.1288, 0.1429]];
    for (got, want) in night_edges().iter().flatten().zip(want.iter().flatten()) {
        assert!((got / 255.0 - want).abs() < 0.002, "{:?}", night_edges().map(|e| e.map(|v| v / 255.0)));
    }
}

#[test]
fn every_run_of_a_row_gives_the_same_pixels() {
    let sky = night_sky(1366, 768);
    let (mut whole, mut parts) = (vec![0; 1366], vec![0; 1366]);
    for y in [0, 75, 300, 767] {
        sky.row(0, y, &mut whole);
        for (i, part) in parts.chunks_mut(97).enumerate() {
            sky.row(i as u32 * 97, y, part);
        }
        assert_eq!(whole, parts);
    }
}

#[test]
fn upright_screens_see_the_whole_width_of_the_ring() {
    let (x, _, r) = moon(1080.0, 1920.0);
    assert!(x - r > 0.0 && x + r < 1100.0);
    pixel(&night_sky(1080, 1920), 1079, 1919);
    pixel(&night_sky(1, 1), 0, 0);
}

#[test]
fn a_ring_elsewhere_is_lit_the_same_way() {
    // The ring of the wallpaper at its own place gives the wallpaper.
    let (x, y, r) = moon(1920.0, 1080.0);
    let sky = night_sky_around(1920, 1080, Halo { x, y, r });
    for (x, y, want) in KNOWN {
        assert!(pixel(&sky, x, y).iter().zip(want).all(|(a, b)| (a - b).abs() <= 2), "{x},{y}");
    }
    let halo = Halo { x: 512.0, y: 340.0, r: 320.0 };
    for sky in [night_sky_around(1024, 768, halo), day_sky_around(1024, 768, halo)] {
        let sum = |x, y| pixel(&sky, x, y).iter().sum::<i32>();
        assert!(sum(512, 16) > sum(512, 60), "light outside, calm inside");
    }
    // Nonsense does not hang or crash.
    let nothing = Halo { x: -9.0, y: 0.0, r: 0.0 };
    pixel(&night_sky_around(3, 2, nothing), 2, 1);
    pixel(&day_sky_around(3, 2, nothing), 2, 1);
}

#[test]
fn the_day_is_that_of_the_wallpaper() {
    // Pixels of `Scene{W: 1920, H: 1080, Mood: Day}.Paint()` in the brand repository, away from the sun.
    let sky = day_sky_around(1920, 1080, Halo { x: 1180.0, y: 700.0, r: 600.0 });
    for (x, y, want) in DAY {
        let got = pixel(&sky, x, y);
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() <= 3), "{x},{y}: {got:?} instead of {want:?}");
    }
}

const DAY: [(u32, u32, [i32; 3]); 9] = [
    (0, 0, [216, 222, 226]),
    (960, 40, [222, 227, 228]),
    (40, 1020, [246, 241, 234]),
    (1919, 1079, [247, 241, 234]),
    (700, 900, [236, 233, 228]),
    (1180, 95, [239, 232, 219]),
    (590, 300, [228, 230, 230]),
    (1800, 500, [237, 236, 231]),
    (300, 600, [232, 232, 230]),
];
