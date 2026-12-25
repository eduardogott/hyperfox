/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;
use std::os::unix::fs::FileExt;

use crate::protocol::{Frame, FRAMES_FD, FRAME_SLOTS, FRAME_SLOT_LEN};
use crate::Session;

/// The pictures of a plugin shown in a tab.
pub struct Surface {
    memory: File,
    slot: u32,
    waiting: bool,
}

impl Surface {
    /// # Safety
    ///
    /// Only call this once, in a plugin whose manifest has `display = "tab"`.
    /// Otherwise the descriptor may belong to something else.
    pub unsafe fn from_host() -> Self {
        Self {
            memory: File::from_raw_fd(FRAMES_FD),
            slot: 0,
            waiting: false,
        }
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

    /// Shows a picture made of RGBA pixels. Transparency is ignored.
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
            .write_all_at(pixels, u64::from(self.slot) * FRAME_SLOT_LEN)?;
        session.send_frame(frame)?;
        self.slot = (self.slot + 1) % FRAME_SLOTS;
        self.waiting = true;
        Ok(())
    }
}
