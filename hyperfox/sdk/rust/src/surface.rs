/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

use std::io;

use crate::protocol::{Frame, FRAME_SLOTS, FRAME_SLOT_LEN};
use crate::Session;

/// The part of the tab that shows the plugin.
pub struct Surface {
    memory: Memory,
    slot: u32,
    waiting: bool,
}

impl Surface {
    /// # Safety
    ///
    /// Only call this once.
    pub unsafe fn new(session: &Session) -> io::Result<Self> {
        Ok(Self {
            memory: Memory::from_host(session.init().frames)?,
            slot: 0,
            waiting: false,
        })
    }

    /// Whether the browser is ready for another frame. It isn't while the tab is
    /// in the background, so don't draw then.
    pub fn is_ready(&self) -> bool {
        !self.waiting
    }

    /// Call this for [`FrameShown`](crate::protocol::ViewEvent::FrameShown).
    pub fn frame_shown(&mut self) {
        self.waiting = false;
    }

    /// Shows a picture made of RGBA pixels. Transparency is ignored. It must not
    /// be larger than the last [`Resize`](crate::protocol::ViewEvent::Resize).
    pub fn present(
        &mut self,
        session: &Session,
        pixels: &[u8],
        width: u32,
        height: u32,
    ) -> io::Result<()> {
        let frame = Frame {
            slot: self.slot,
            width,
            height,
        };
        if self.waiting
            || !frame.is_valid()
            || pixels.len() as u64 != u64::from(width) * u64::from(height) * 4
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.memory
            .write(pixels, u64::from(self.slot) * FRAME_SLOT_LEN)?;
        session.send_frame(frame)?;
        self.slot = (self.slot + 1) % FRAME_SLOTS;
        self.waiting = true;
        Ok(())
    }
}

#[cfg(unix)]
struct Memory(std::fs::File);

#[cfg(unix)]
impl Memory {
    unsafe fn from_host(fd: u64) -> io::Result<Self> {
        use std::os::fd::FromRawFd;
        let fd = fd.try_into().map_err(io::Error::other)?;
        Ok(Self(std::fs::File::from_raw_fd(fd)))
    }

    fn write(&self, bytes: &[u8], offset: u64) -> io::Result<()> {
        use std::os::unix::fs::FileExt;
        self.0.write_all_at(bytes, offset)
    }
}

/// The start of the mapping, which lasts as long as the process.
#[cfg(windows)]
struct Memory(*mut u8);

// SAFETY: only `write` uses the pointer, and it is valid in every thread.
#[cfg(windows)]
unsafe impl Send for Memory {}

#[cfg(windows)]
impl Memory {
    unsafe fn from_host(handle: u64) -> io::Result<Self> {
        use windows_sys::Win32::System::Memory::{MapViewOfFile, FILE_MAP_WRITE};
        let view = MapViewOfFile(handle as _, FILE_MAP_WRITE, 0, 0, 0);
        if view.Value.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(view.Value.cast()))
    }

    fn write(&mut self, bytes: &[u8], offset: u64) -> io::Result<()> {
        use windows_sys::Win32::System::Memory::{VirtualAlloc, MEM_COMMIT, PAGE_READWRITE};
        // SAFETY: `present` checks that the bytes fit in a slot. The memory is
        // only reserved at first, so make sure that it exists.
        unsafe {
            let target = self.0.add(offset as usize);
            if VirtualAlloc(target.cast(), bytes.len(), MEM_COMMIT, PAGE_READWRITE).is_null() {
                return Err(io::Error::last_os_error());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), target, bytes.len());
        }
        Ok(())
    }
}
