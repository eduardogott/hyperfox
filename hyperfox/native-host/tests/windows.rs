/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Covers what is different on Windows. `host.rs` has the rest.
#![cfg(windows)]

use std::fs;
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use hyperfox_plugin_sdk::protocol::{
    read_message, write_message, BrowserToHost, Frame, HostToBrowser, Sandbox, ViewEvent,
    PROTOCOL_VERSION,
};
use windows_sys::Win32::System::Memory::{MapViewOfFile, OpenFileMappingW, FILE_MAP_READ};

const ID: &str = "org.example.probe";

struct Host(Child);

impl Host {
    fn send(&mut self, message: BrowserToHost) {
        write_message(self.0.stdin.as_mut().unwrap(), &message).unwrap();
    }

    fn receive(&mut self) -> HostToBrowser {
        read_message(self.0.stdout.as_mut().unwrap())
            .unwrap()
            .expect("host closed the connection")
    }
}

fn install(plugins: &Path, permissions: &str) {
    let directory = plugins.join(ID);
    fs::create_dir_all(&directory).unwrap();
    let examples = Path::new(env!("CARGO_BIN_EXE_hyperfox-host")).with_file_name("examples");
    fs::copy(
        examples.join("probe-plugin.exe"),
        directory.join("probe.exe"),
    )
    .unwrap();
    let manifest = format!(
        r#"
manifest_version = 1
[plugin]
id = "{ID}"
name = "Probe"
version = "1.0.0"
[api]
min = 1
max = 1
[executable]
windows-{} = "probe.exe"
[[handlers]]
match = "https://example.org/*"
{permissions}
"#,
        std::env::consts::ARCH
    );
    fs::write(directory.join("plugin.toml"), manifest).unwrap();
}

/// Returns what the plugin could do, and how it was isolated. With a server, it
/// only tries to reach that.
fn run(permissions: &str, server: &str) -> (String, Sandbox) {
    let root = tempfile::tempdir().unwrap();
    install(&root.path().join("plugins"), permissions);
    let secrets = root.path().join("secrets");
    fs::create_dir(&secrets).unwrap();
    fs::write(secrets.join("secret"), "hunter2").unwrap();
    fs::write(secrets.join("spare"), "").unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();

    let mut host = Host(
        Command::new(env!("CARGO_BIN_EXE_hyperfox-host"))
            .arg("--plugin-dir")
            .arg(root.path().join("plugins"))
            .arg("--data-dir")
            .arg(root.path().join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    host.send(BrowserToHost::Hello {
        protocol_version: PROTOCOL_VERSION,
    });
    let sandbox = match host.receive() {
        HostToBrowser::Hello { plugins, .. } => plugins[0].sandbox,
        other => panic!("unexpected {other:?}"),
    };
    eprintln!("isolation: {sandbox:?}");
    host.send(BrowserToHost::Activate {
        request_id: 1,
        plugin_id: ID.into(),
        url: "https://example.org/a".into(),
    });
    let frames = match host.receive() {
        HostToBrowser::Activated { frames, .. } => frames,
        other => panic!("unexpected {other:?}"),
    };

    host.send(BrowserToHost::View {
        instance_id: 1,
        event: ViewEvent::Resize {
            width: 30,
            height: 20,
            scale: 1.0,
        },
    });
    let frame = Frame {
        slot: 0,
        width: 30,
        height: 20,
    };
    assert_eq!(
        host.receive(),
        HostToBrowser::Frame {
            instance_id: 1,
            frame,
        }
    );
    let name: Vec<u16> = frames.encode_utf16().chain([0]).collect();
    // SAFETY: the host made sure that the frame is there.
    unsafe {
        let mapping = OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr());
        assert!(!mapping.is_null(), "{}", std::io::Error::last_os_error());
        let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
        let pixels = std::slice::from_raw_parts(view.Value.cast::<u8>(), 30 * 20 * 4);
        assert_eq!(pixels, [1, 2, 3, 255].repeat(30 * 20));
    }

    let target = format!(
        "{}|{}|{}|{server}",
        secrets.display(),
        std::process::id(),
        listener.local_addr().unwrap().port()
    );
    host.send(BrowserToHost::View {
        instance_id: 1,
        event: ViewEvent::Text { text: target },
    });
    let worked = match host.receive() {
        HostToBrowser::Copy { text, .. } => text,
        other => panic!("unexpected {other:?}"),
    };
    drop(host.0.stdin.take());
    assert!(host.0.wait().unwrap().success());
    let kept = root.path().join("data").join(ID).join("file");
    assert_eq!(fs::read_to_string(kept).unwrap(), "kept");
    (worked, sandbox)
}

const NETWORK: &str = "[permissions]\nrequired = [\"network\"]";

#[test]
fn plugin_is_isolated() {
    // Windows keeps isolated programs from reaching servers on this computer
    // even with the permission.
    for permissions in ["", NETWORK] {
        let (worked, sandbox) = run(permissions, "");
        let expected = match sandbox {
            Sandbox::Full => "",
            Sandbox::None => "read,list,write,create,delete,process,loopback,change-plugin",
        };
        assert_eq!(worked, expected);
    }
}

/// Needs the internet and real Windows.
#[test]
#[ignore]
fn permission_decides_about_the_network() {
    for (permissions, expected) in [("", "false"), (NETWORK, "true")] {
        let (worked, sandbox) = run(permissions, "github.com:443");
        assert_eq!((worked.as_str(), sandbox), (expected, Sandbox::Full));
    }
}
