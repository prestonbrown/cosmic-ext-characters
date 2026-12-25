//! Shared-memory buffers for the panel's surface.

use std::io;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};

use wayland_client::QueueHandle;
use wayland_client::protocol::{
    wl_buffer::WlBuffer,
    wl_shm::{Format, WlShm},
};

use super::wire::Wire;

/// One ARGB buffer and the memory behind it. The compositor reads `busy` buffers.
pub struct Buffer {
    pub proxy: WlBuffer,
    pub size: (u32, u32),
    pub busy: bool,
    map: *mut u8,
    len: usize,
}

// SAFETY: the mapping is owned by this value alone and only written through `&mut self`.
unsafe impl Send for Buffer {}

impl Buffer {
    /// A buffer of `size` device pixels; `id` comes back with its release event.
    pub fn new(
        shm: &WlShm,
        qh: &QueueHandle<Wire>,
        size: (u32, u32),
        id: usize,
    ) -> io::Result<Buffer> {
        let (w, h) = size;
        let len = w as usize * h as usize * 4;
        // SAFETY: a plain memfd; the result is checked before it becomes an owned descriptor.
        let fd = unsafe {
            let fd = libc::memfd_create(c"characters-panel".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            OwnedFd::from_raw_fd(fd)
        };
        let file = std::fs::File::from(fd);
        file.set_len(len as u64)?;
        // SAFETY: maps the whole file just sized; unmapped once, in `drop`.
        let map = unsafe {
            use std::os::fd::AsRawFd;
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if map == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let pool = shm.create_pool(file.as_fd(), len as i32, qh, ());
        let proxy = pool.create_buffer(
            0,
            w as i32,
            h as i32,
            (w * 4) as i32,
            Format::Argb8888,
            qh,
            id,
        );
        pool.destroy();
        Ok(Buffer {
            proxy,
            size,
            busy: false,
            map: map.cast(),
            len,
        })
    }

    /// Fills the buffer from premultiplied RGBA bytes, as iced's software renderer returns them.
    pub fn write_rgba(&mut self, rgba: &[u8]) {
        // SAFETY: `map` is `len` writable bytes for as long as `self` lives.
        let out = unsafe { std::slice::from_raw_parts_mut(self.map, self.len) };
        rgba_to_argb(rgba, out);
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        self.proxy.destroy();
        // SAFETY: the mapping made in `new`, unmapped exactly once.
        unsafe { libc::munmap(self.map.cast(), self.len) };
    }
}

/// Wayland's ARGB8888 is a little-endian word: blue comes first in memory.
fn rgba_to_argb(rgba: &[u8], out: &mut [u8]) {
    for (from, to) in rgba.chunks_exact(4).zip(out.chunks_exact_mut(4)) {
        to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pixels_are_reordered_for_the_compositor() {
        let mut out = [0; 8];
        rgba_to_argb(&[1, 2, 3, 4, 10, 20, 30, 40], &mut out);
        assert_eq!(out, [3, 2, 1, 4, 30, 20, 10, 40]);
    }
}
