/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Memory that a plugin shown in a tab writes its pictures to, and that the
//! browser reads as a file.

use std::fs::File;
use std::io;

#[cfg(target_os = "linux")]
pub struct FrameMemory(File);

#[cfg(target_os = "linux")]
impl FrameMemory {
    pub fn new() -> io::Result<Self> {
        use hyperfox_plugin_sdk::protocol::{FRAME_SLOTS, FRAME_SLOT_LEN};
        use std::os::fd::FromRawFd;

        // SAFETY: the name is a C string, and the descriptor is new. Launched
        // plugins inherit it; see `sandbox`.
        let file = unsafe {
            let fd = libc::memfd_create(c"hyperfox-frames".as_ptr(), libc::MFD_ALLOW_SEALING);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            File::from_raw_fd(fd)
        };
        // Only the parts that get written take up memory.
        file.set_len(u64::from(FRAME_SLOTS) * FRAME_SLOT_LEN)?;
        let frames = Self(file);
        let seals = libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;
        // SAFETY: plain system call on an open descriptor.
        if unsafe { libc::fcntl(frames.fd(), libc::F_ADD_SEALS, seals) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(frames)
    }

    pub fn fd(&self) -> i32 {
        use std::os::fd::AsRawFd;
        self.0.as_raw_fd()
    }

    pub fn path(&self) -> String {
        format!("/proc/{}/fd/{}", std::process::id(), self.fd())
    }
}

/// Manifests that need this are rejected on other systems.
#[cfg(not(target_os = "linux"))]
pub struct FrameMemory(File);

#[cfg(not(target_os = "linux"))]
impl FrameMemory {
    pub fn new() -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn path(&self) -> String {
        unreachable!()
    }
}
