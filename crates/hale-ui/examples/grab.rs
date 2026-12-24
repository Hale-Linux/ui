//! Copies what every monitor shows into a PNG file, straight from the display driver. For drivers like
//! vkms, whose monitors only exist in the kernel. Needs root; for the tests in tests/vm.
//!
//! grab FOLDER    writes FOLDER/DRIVER-NUMBER.png

#![allow(unsafe_code)]

use drm::{Device as _, control::Device as _};
use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufWriter},
    os::fd::{AsFd, BorrowedFd},
    path::Path,
};

struct Card(File);

impl AsFd for Card {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl drm::Device for Card {}
impl drm::control::Device for Card {}

fn main() -> io::Result<()> {
    let folder = std::env::args().nth(1).ok_or_else(|| io::Error::other("usage: grab FOLDER"))?;
    for entry in fs::read_dir("/dev/dri")?.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("card")) {
        let card = Card(OpenOptions::new().read(true).write(true).open(entry.path())?);
        let driver = card.get_driver()?.name().to_string_lossy().into_owned();
        for (i, crtc) in card.resource_handles()?.crtcs().iter().enumerate() {
            let Some(shown) = card.get_crtc(*crtc)?.framebuffer() else { continue };
            let info = card.get_framebuffer(shown)?;
            let Some(handle) = info.buffer() else { return Err(io::Error::other("only root may look")) };
            let (w, h) = info.size();
            let (pitch, length) = (info.pitch() as usize, info.pitch() as usize * h as usize);
            let at = drm_ffi::mode::dumbbuffer::map(card.as_fd(), handle.into(), 0, 0)?.offset;
            let mut data = Vec::with_capacity(w as usize * h as usize * 3);
            // SAFETY: the driver said where the buffer is and how large; it is only read, and only until
            // it is unmapped at the end of the block.
            unsafe {
                let start = mmap(std::ptr::null_mut(), length, ProtFlags::READ, MapFlags::SHARED, &card, at)?;
                let all = std::slice::from_raw_parts(start.cast::<u8>(), length);
                for row in all.chunks_exact(pitch) {
                    data.extend(row[..w as usize * 4].as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]));
                }
                munmap(start, length)?;
            }
            let path = Path::new(&folder).join(format!("{driver}-{i}.png"));
            let mut png = png::Encoder::new(BufWriter::new(File::create(&path)?), w, h);
            png.set_color(png::ColorType::Rgb);
            png.write_header().and_then(|mut p| p.write_image_data(&data)).map_err(io::Error::other)?;
            println!("{} {w}x{h}", path.display());
        }
    }
    Ok(())
}
