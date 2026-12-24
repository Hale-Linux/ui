//! The picture of a person. It comes from somebody else, so everything about it is doubted: how large the
//! file is, how large it says the picture is, and whether it is a picture at all.

use crate::picture::Picture;
use std::{
    fs::File,
    io::{Cursor, Read},
    panic::catch_unwind,
    path::Path,
};
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

/// The largest file that is read.
const FILE: u64 = 12 << 20;
/// The longest side, and the most pixels, that are unpacked.
const SIDE: usize = 8192;
const PIXELS: usize = 16 << 20;
/// The side of what is kept: enough for the largest place it is shown at.
const KEPT: usize = 512;

/// A small square picture of a person. It can be made in another thread.
#[derive(Clone, PartialEq, Eq)]
pub struct Portrait {
    side: usize,
    rgba: Vec<u8>,
}

impl std::fmt::Debug for Portrait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Portrait {}", self.side)
    }
}

impl Portrait {
    /// Reads a PNG or JPEG file. `None` for everything else, whatever is wrong with it.
    pub fn read(path: &Path) -> Option<Self> {
        use rustix::fs::{Mode, OFlags, open};
        // A pipe in the place of the picture must not stop anybody from logging in.
        let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOCTTY | OFlags::CLOEXEC;
        let file = File::from(open(path, flags, Mode::empty()).ok()?);
        let about = file.metadata().ok()?;
        if !about.is_file() || about.len() > FILE {
            return None;
        }
        let mut data = Vec::new();
        file.take(FILE + 1).read_to_end(&mut data).ok()?;
        Self::decode(&data)
    }

    /// Unpacks a PNG or JPEG picture and keeps its middle.
    pub fn decode(data: &[u8]) -> Option<Self> {
        if data.len() as u64 > FILE {
            return None;
        }
        // Both decoders return errors; should one ever panic, there is no picture either.
        let (width, height, rgba) = catch_unwind(|| match data {
            [0x89, b'P', b'N', b'G', ..] => png(data),
            [0xFF, 0xD8, 0xFF, ..] => jpeg(data),
            _ => None,
        })
        .ok()??;
        (rgba.len() == width * height * 4).then(|| middle(width, height, &rgba))?
    }

    /// The picture as a circle of so many pixels.
    pub fn round(&self, size: u32) -> Option<Picture> {
        let side = u32::try_from(self.side).ok()?;
        Some(Picture::from_rgba(side, side, &self.rgba)?.round(size))
    }
}

fn fits(width: usize, height: usize) -> bool {
    (1..=SIDE).contains(&width) && (1..=SIDE).contains(&height) && width * height <= PIXELS
}

fn png(data: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let limits = png::Limits { bytes: PIXELS * 8 };
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(data), limits);
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let (width, height) = (reader.info().width as usize, reader.info().height as usize);
    if !fits(width, height) {
        return None;
    }
    let mut out = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut out).ok()?;
    out.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => out,
        png::ColorType::GrayscaleAlpha => {
            out.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect()
        }
        _ => return None,
    };
    Some((width, height, rgba))
}

fn jpeg(data: &[u8]) -> Option<(usize, usize, Vec<u8>)> {
    let options =
        DecoderOptions::new_safe().set_max_width(SIDE).set_max_height(SIDE).jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(data), options);
    decoder.decode_headers().ok()?;
    let (width, height) = decoder.dimensions()?;
    if !fits(width, height) {
        return None;
    }
    Some((width, height, decoder.decode().ok()?))
}

/// The largest square in the middle, made smaller by averaging.
fn middle(width: usize, height: usize, rgba: &[u8]) -> Option<Portrait> {
    let whole = width.min(height);
    let (left, top) = ((width - whole) / 2, (height - whole) / 2);
    let side = whole.min(KEPT);
    let mut out = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        let rows = top + y * whole / side..top + (y + 1) * whole / side;
        for x in 0..side {
            let columns = left + x * whole / side..left + (x + 1) * whole / side;
            let (mut sum, mut alpha, mut count) = ([0u32; 3], 0u32, 0u32);
            for row in rows.clone() {
                let line = rgba.get((row * width + columns.start) * 4..(row * width + columns.end) * 4)?;
                for p in line.as_chunks::<4>().0 {
                    let a = u32::from(p[3]);
                    sum.iter_mut().zip(p).for_each(|(s, v)| *s += u32::from(*v) * a);
                    (alpha, count) = (alpha + a, count + 1);
                }
            }
            out.extend(sum.map(|s| (s / alpha.max(1)) as u8));
            out.push((alpha / count.max(1)) as u8);
        }
    }
    Some(Portrait { side, rgba: out })
}

#[cfg(test)]
mod tests;
