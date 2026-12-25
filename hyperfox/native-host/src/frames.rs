/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Memory that plugins write their pictures to and the browser reads.

use std::io;

use hyperfox_plugin_sdk::protocol::{Frame, FRAME_SLOTS, FRAME_SLOT_LEN};

#[cfg(target_os = "linux")]
pub use linux::FrameMemory;
#[cfg(windows)]
pub use windows::FrameMemory;

/// Only the parts that get written take up memory.
const LEN: u64 = FRAME_SLOTS as u64 * FRAME_SLOT_LEN;

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::File;
    use std::os::fd::{AsRawFd, FromRawFd};

    use super::*;

    pub struct FrameMemory(File);

    impl FrameMemory {
        pub fn new() -> io::Result<Self> {
            // SAFETY: the name is a C string, and the descriptor is new. Launched
            // plugins inherit it; see `sandbox`.
            let file = unsafe {
                let fd = libc::memfd_create(c"hyperfox-frames".as_ptr(), libc::MFD_ALLOW_SEALING);
                if fd < 0 {
                    return Err(io::Error::last_os_error());
                }
                File::from_raw_fd(fd)
            };
            file.set_len(LEN)?;
            let frames = Self(file);
            let seals = libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;
            // SAFETY: plain system call on an open descriptor.
            if unsafe { libc::fcntl(frames.fd(), libc::F_ADD_SEALS, seals) } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(frames)
        }

        pub fn fd(&self) -> i32 {
            self.0.as_raw_fd()
        }

        /// What the browser opens.
        pub fn name(&self) -> String {
            format!("/proc/{}/fd/{}", std::process::id(), self.fd())
        }

        /// Whether the browser can safely read the frame.
        pub fn holds(&self, frame: &Frame) -> bool {
            frame.is_valid()
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::hash::{BuildHasher, RandomState};
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::ptr;

    use windows_sys::Win32::Foundation::{
        GetLastError, ERROR_ALREADY_EXISTS, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, VirtualAlloc, FILE_MAP_WRITE,
        MEMORY_MAPPED_VIEW_ADDRESS, MEM_COMMIT, PAGE_READWRITE, SEC_RESERVE,
    };

    use super::*;

    pub struct FrameMemory {
        mapping: OwnedHandle,
        name: String,
        view: MEMORY_MAPPED_VIEW_ADDRESS,
    }

    impl FrameMemory {
        pub fn new() -> io::Result<Self> {
            let state = RandomState::new();
            let name = format!(
                r"Local\hyperfox-frames-{:016x}{:016x}",
                state.hash_one(0),
                state.hash_one(1)
            );
            let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
            // SAFETY: the name is terminated, and the new handle has one owner.
            unsafe {
                let handle = CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    ptr::null(),
                    PAGE_READWRITE | SEC_RESERVE,
                    (LEN >> 32) as u32,
                    LEN as u32,
                    wide.as_ptr(),
                );
                let error = GetLastError();
                if handle.is_null() {
                    return Err(io::Error::from_raw_os_error(error as i32));
                }
                let mapping = OwnedHandle::from_raw_handle(handle);
                if error == ERROR_ALREADY_EXISTS {
                    return Err(io::ErrorKind::AlreadyExists.into());
                }
                let view = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, 0);
                if view.Value.is_null() {
                    return Err(io::Error::last_os_error());
                }
                Ok(Self {
                    mapping,
                    name,
                    view,
                })
            }
        }

        pub fn handle(&self) -> HANDLE {
            self.mapping.as_raw_handle()
        }

        /// What the browser opens.
        pub fn name(&self) -> String {
            self.name.clone()
        }

        /// Whether the browser can safely read the frame. That would crash it if
        /// the plugin announced memory that doesn't exist yet.
        pub fn holds(&self, frame: &Frame) -> bool {
            if !frame.is_valid() {
                return false;
            }
            let offset = u64::from(frame.slot) * FRAME_SLOT_LEN;
            let len = frame.width as usize * frame.height as usize * 4;
            // SAFETY: valid frames are inside the view. Committing memory again
            // doesn't change it.
            unsafe {
                let start = self.view.Value.byte_add(offset as usize);
                !VirtualAlloc(start, len, MEM_COMMIT, PAGE_READWRITE).is_null()
            }
        }
    }

    impl Drop for FrameMemory {
        fn drop(&mut self) {
            // SAFETY: nothing else points into the view.
            unsafe { UnmapViewOfFile(self.view) };
        }
    }
}

/// Plugins are rejected on other systems.
#[cfg(not(any(target_os = "linux", windows)))]
pub struct FrameMemory(std::convert::Infallible);

#[cfg(not(any(target_os = "linux", windows)))]
impl FrameMemory {
    pub fn new() -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn name(&self) -> String {
        match self.0 {}
    }

    pub fn holds(&self, _: &Frame) -> bool {
        match self.0 {}
    }
}
