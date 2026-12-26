/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Starts plugin processes and restricts what they can reach.
//! `hyperfox/docs/security.md` describes the policy and what it doesn't cover.

use std::ffi::OsString;
use std::path::Path;

use hyperfox_plugin_sdk::protocol::Sandbox;

use crate::frames::FrameMemory;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(target_os = "linux")]
use linux as system;
#[cfg(target_os = "linux")]
pub use linux::{launch, LAUNCH_FLAG};
#[cfg(not(any(target_os = "linux", windows)))]
use unsupported as system;
#[cfg(windows)]
use windows as system;

pub use system::{detect, frames_for_plugin, spawn, Process};

/// The rest of the browser's environment is withheld from plugins. Isolated ones
/// get even less.
const FORWARDED_ENV: &[&str] = &[
    "HOME",
    "LANG",
    "LOGNAME",
    "PATH",
    "SYSTEMROOT",
    "TEMP",
    "TMP",
    "TMPDIR",
    "TZ",
    "USER",
    "USERPROFILE",
    "XDG_DATA_DIRS",
];

pub struct Policy<'a> {
    /// Names the plugin's identity on Windows.
    #[cfg_attr(not(windows), expect(dead_code))]
    pub plugin_id: &'a str,
    pub sandbox: Sandbox,
    pub frames: &'a FrameMemory,
    pub executable: &'a Path,
    pub directory: &'a Path,
    pub data_dir: &'a Path,
    pub network: bool,
}

fn environment() -> impl Iterator<Item = (OsString, OsString)> {
    std::env::vars_os().filter(|(name, _)| {
        name.to_str().is_some_and(|name| {
            name.starts_with("LC_") || FORWARDED_ENV.iter().any(|n| name.eq_ignore_ascii_case(n))
        })
    })
}

/// Plugins are rejected on these systems.
#[cfg(not(any(target_os = "linux", windows)))]
mod unsupported {
    use std::convert::Infallible;
    use std::io;
    use std::process::{ChildStdin, ChildStdout};

    use crate::frames::FrameMemory;

    pub fn frames_for_plugin(_: &FrameMemory) -> u64 {
        0
    }

    pub struct Process(Infallible);

    impl Process {
        pub fn try_wait(&mut self) -> io::Result<Option<bool>> {
            match self.0 {}
        }

        pub fn kill(&mut self) {
            match self.0 {}
        }
    }

    pub fn detect() -> super::Sandbox {
        super::Sandbox::None
    }

    pub fn spawn(_: &super::Policy) -> io::Result<(Process, ChildStdin, ChildStdout)> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
