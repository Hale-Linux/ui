use super::*;

fn png_of(width: u32, height: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(color);
    encoder.write_header().unwrap().write_image_data(data).unwrap();
    file
}

/// 8 by 8 pixels, all of one red, as a camera would write them.
const JPEG: &[u8] = include_bytes!("red.jpg");

#[test]
fn both_kinds_are_read_and_the_middle_is_kept() {
    // Left and right of the middle square is white.
    let data: Vec<u8> =
        (0..40 * 20).flat_map(|i| if (10..30).contains(&(i % 40)) { [9, 80, 200] } else { [255; 3] }).collect();
    let portrait = Portrait::decode(&png_of(40, 20, png::ColorType::Rgb, &data)).unwrap();
    assert_eq!(portrait.side, 20);
    assert!(portrait.rgba.as_chunks::<4>().0.iter().all(|p| *p == [9, 80, 200, 255]));
    assert_eq!(portrait.round(33).unwrap().width(), 33);

    let grey = Portrait::decode(&png_of(1, 1, png::ColorType::Grayscale, &[77])).unwrap();
    assert_eq!(grey.rgba, [77, 77, 77, 255]);

    let red = Portrait::decode(JPEG).unwrap();
    let [r, g, b, a] = red.rgba[..4] else { panic!() };
    assert!(r > 180 && g < 60 && b < 60 && a == 255, "{:?}", &red.rgba[..4]);
}

#[test]
fn large_ones_become_small() {
    let data: Vec<u8> = (0..1500 * 1100).flat_map(|i| [(i % 1500 / 6) as u8, 10, 20]).collect();
    let portrait = Portrait::decode(&png_of(1500, 1100, png::ColorType::Rgb, &data)).unwrap();
    assert_eq!((portrait.side, portrait.rgba.len()), (KEPT, KEPT * KEPT * 4));
}

#[test]
fn whatever_the_file_says_nothing_breaks() {
    let good = png_of(16, 16, png::ColorType::Rgb, &[120; 768]);
    for file in [&good[..], JPEG] {
        for cut in 0..file.len() {
            let _ = Portrait::decode(&file[..cut]);
        }
        // Every byte wrong once, and the same place wrong in several ways.
        for at in 0..file.len() {
            for wrong in [0x00, 0x7F, 0xFF, file[at] ^ 0x10] {
                let mut bad = file.to_vec();
                bad[at] = wrong;
                let _ = Portrait::decode(&bad);
            }
        }
    }
    for text in [&b""[..], b"GIF89a", b"<svg/>", b"\x89PNG", b"\xFF\xD8\xFF", &[0xFF; 4000]] {
        assert!(Portrait::decode(text).is_none());
    }
}

#[test]
fn a_picture_that_says_it_is_endless_is_not_unpacked() {
    let mut png = png_of(16, 16, png::ColorType::Rgb, &[1; 768]);
    png[16..24].copy_from_slice(&[0, 0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF]);
    let sum = crc(&png[12..29]);
    png[29..33].copy_from_slice(&sum.to_be_bytes());
    assert!(Portrait::decode(&png).is_none());
    let mut jpeg = JPEG.to_vec();
    let frame = jpeg.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap();
    jpeg[frame + 5..frame + 9].copy_from_slice(&[0xFF; 4]);
    assert!(Portrait::decode(&jpeg).is_none());
    assert!(fits(4096, 4096) && !fits(8192, 8192) && !fits(0, 9));
}

fn crc(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |c, b| {
        (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 })
    })
}

#[test]
fn only_files_are_read() {
    let folder = std::env::temp_dir().join(format!("hale-portrait-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (pipe, file) = (folder.join("pipe"), folder.join("file"));
    rustix::fs::mknodat(rustix::fs::CWD, &pipe, rustix::fs::FileType::Fifo, rustix::fs::Mode::from_raw_mode(0o600), 0)
        .unwrap();
    std::fs::write(&file, JPEG).unwrap();
    assert!(Portrait::read(&file).is_some());
    for nothing in [&pipe, &folder, &folder.join("missing"), Path::new("/dev/zero")] {
        assert!(Portrait::read(nothing).is_none(), "{}", nothing.display());
    }
    File::create(&file).unwrap().set_len(FILE + 1).unwrap();
    assert!(Portrait::read(&file).is_none());
    std::fs::remove_dir_all(folder).unwrap();
}
