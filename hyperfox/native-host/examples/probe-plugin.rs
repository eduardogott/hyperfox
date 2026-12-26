/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! The plugin for `tests/windows.rs`. Tries to escape from the sandbox and
//! reports what worked.

use std::fs::{self, OpenOptions};
use std::io;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use hyperfox_plugin_sdk::protocol::ViewEvent;
use hyperfox_plugin_sdk::{HostEvent, Session, Surface};

#[cfg(windows)]
fn open_process(id: u32) -> io::Result<()> {
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_VM_READ};
    // SAFETY: the handle isn't used, and closes together with this process.
    if unsafe { OpenProcess(PROCESS_VM_READ, 0, id) }.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn open_process(_: u32) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

fn attack(secrets: &Path, victim: u32, port: u16) -> String {
    let secret = secrets.join("secret");
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let attempts = [
        ("read", fs::read(&secret).map(drop)),
        ("list", fs::read_dir(secrets).map(drop)),
        (
            "write",
            OpenOptions::new().append(true).open(&secret).map(drop),
        ),
        ("create", fs::write(secrets.join("new"), "x")),
        ("delete", fs::remove_file(secrets.join("spare"))),
        ("process", open_process(victim)),
        (
            "loopback",
            TcpStream::connect_timeout(&address, Duration::from_secs(2)).map(drop),
        ),
        (
            "change-plugin",
            std::env::current_exe().and_then(|exe| fs::write(exe.with_file_name("new"), "x")),
        ),
    ];
    let worked: Vec<_> = attempts
        .iter()
        .filter(|(_, result)| result.is_ok())
        .map(|(name, _)| *name)
        .collect();
    worked.join(",")
}

fn main() -> io::Result<()> {
    let (events, inbox) = mpsc::channel();
    let session = Session::start(move |event| {
        let _ = events.send(event);
    })?;
    // SAFETY: nothing else does this.
    let mut surface = unsafe { Surface::new(&session)? };
    let data_dir = PathBuf::from(&session.init().data_dir);
    fs::create_dir_all(data_dir.join("a"))?;
    fs::write(data_dir.join("a/new"), "kept")?;
    fs::rename(data_dir.join("a/new"), data_dir.join("file"))?;
    fs::read("plugin.toml")?;
    session.ready()?;
    for event in inbox {
        match event {
            HostEvent::View(ViewEvent::Text { text }) => {
                let mut target = text.split('|');
                let mut next = || target.next().unwrap_or_default();
                let secrets = PathBuf::from(next());
                let victim = next().parse().map_err(io::Error::other)?;
                let port = next().parse().map_err(io::Error::other)?;
                let worked = match next() {
                    "" => attack(&secrets, victim, port),
                    server => TcpStream::connect(server).is_ok().to_string(),
                };
                session.copy(&worked)?;
            }
            HostEvent::View(ViewEvent::Resize { width, height, .. }) => {
                let pixels = [1, 2, 3, 255].repeat((width * height) as usize);
                surface.present(&session, &pixels, width, height)?;
            }
            HostEvent::View(_) => {}
            HostEvent::Shutdown => break,
        }
    }
    Ok(())
}
