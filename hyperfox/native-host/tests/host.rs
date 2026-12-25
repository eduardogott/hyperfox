/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Drives the real host binary with a plugin written in Python, so the tests
//! also cover the protocol from outside the Rust SDK.
#![cfg(unix)]

use std::fs;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use hyperfox_plugin_sdk::protocol::{
    read_message, write_message, BrowserToHost, HostToBrowser, PROTOCOL_VERSION,
};

const ID: &str = "org.example.test";

const PRELUDE: &str = r#"#!/usr/bin/env python3
import json, os, struct, sys, time
def read():
    header = sys.stdin.buffer.read(4)
    if len(header) < 4:
        return None
    return json.loads(sys.stdin.buffer.read(struct.unpack("<I", header)[0]))
def send(message):
    body = json.dumps(message).encode()
    sys.stdout.buffer.write(struct.pack("<I", len(body)) + body)
    sys.stdout.buffer.flush()
init = read()
"#;

/// Echoes every address back, which makes deliveries observable.
const ECHO: &str = r#"
send({"type": "ready"})
send({"type": "openInBrowser", "url": init["url"]})
while (message := read()) and message["type"] != "shutdown":
    send({"type": "openInBrowser", "url": message["url"]})
open(os.path.join(init["dataDir"], "stopped"), "w").close()
"#;

struct Fixture {
    child: Child,
    root: tempfile::TempDir,
}

impl Fixture {
    fn new(script: &str, extra_manifest: &str) -> Self {
        Self::with_env(script, extra_manifest, &[])
    }

    fn with_env(script: &str, extra_manifest: &str, env: &[(&str, &str)]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let plugin = root.path().join("plugins").join(ID);
        fs::create_dir_all(&plugin).unwrap();
        let executable = plugin.join("plugin.py");
        fs::write(&executable, format!("{PRELUDE}{script}")).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(
            plugin.join("plugin.toml"),
            format!(
                r#"
manifest_version = 1
[plugin]
id = "{ID}"
name = "Test"
version = "1.0.0"
[api]
min = 1
max = 1
[executable]
{}-{} = "plugin.py"
[[handlers]]
match = "https://example.org/*"
{extra_manifest}
"#,
                std::env::consts::OS,
                std::env::consts::ARCH
            ),
        )
        .unwrap();
        let broken = root.path().join("plugins/org.example.broken");
        fs::create_dir_all(&broken).unwrap();
        fs::write(broken.join("plugin.toml"), "nonsense").unwrap();

        // The browser leaks descriptors into its children too.
        let child = Command::new("sh")
            .args(["-c", r#"exec 9<"$0"; exec "$0" "$@""#])
            .arg(env!("CARGO_BIN_EXE_hyperfox-host"))
            .arg("--plugin-dir")
            .arg(root.path().join("plugins"))
            .arg("--data-dir")
            .arg(root.path().join("data"))
            .args(["--startup-timeout-ms", "1500"])
            .env("SECRET_TOKEN", "hunter2")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .envs(env.iter().copied())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self { child, root }
    }

    fn send(&mut self, message: BrowserToHost) {
        write_message(self.child.stdin.as_mut().unwrap(), &message).unwrap();
    }

    fn receive(&mut self) -> HostToBrowser {
        read_message(self.child.stdout.as_mut().unwrap())
            .unwrap()
            .expect("host closed the connection")
    }

    fn activate(&mut self, request_id: u64, url: &str) {
        self.send(BrowserToHost::Activate {
            request_id,
            plugin_id: ID.into(),
            url: url.into(),
        });
    }

    fn expect_opened(&mut self, expected: &str) {
        match self.receive() {
            HostToBrowser::OpenInBrowser { url, .. } => assert_eq!(url, expected),
            other => panic!("unexpected {other:?}"),
        }
    }

    fn disconnect(mut self) -> tempfile::TempDir {
        drop(self.child.stdin.take());
        assert!(self.child.wait().unwrap().success());
        self.root
    }
}

fn activated(request_id: u64, instance_id: u64) -> HostToBrowser {
    HostToBrowser::Activated {
        request_id,
        instance_id,
        frames: None,
    }
}

fn stopped_marker(root: &Path) -> bool {
    root.join("data").join(ID).join("stopped").exists()
}

#[test]
fn lists_valid_and_rejected_plugins() {
    let mut host = Fixture::new(ECHO, "");
    host.send(BrowserToHost::Hello {
        protocol_version: PROTOCOL_VERSION,
    });
    match host.receive() {
        HostToBrowser::Hello {
            plugins, rejected, ..
        } => {
            assert_eq!(plugins.len(), 1);
            assert_eq!(plugins[0].matches, ["https://example.org/*"]);
            assert_eq!(rejected.len(), 1);
            assert_eq!(rejected[0].directory, "org.example.broken");
        }
        other => panic!("unexpected {other:?}"),
    }
    host.disconnect();
}

#[test]
fn reuses_one_instance_and_shuts_it_down() {
    let mut host = Fixture::new(ECHO, "");
    host.activate(1, "https://example.org/a");
    assert_eq!(host.receive(), activated(1, 1));
    host.expect_opened("https://example.org/a");
    host.activate(2, "https://example.org/b");
    assert_eq!(host.receive(), activated(2, 1));
    host.expect_opened("https://example.org/b");
    let root = host.disconnect();
    assert!(stopped_marker(root.path()));
}

#[test]
fn requests_made_during_startup_wait_for_ready() {
    let mut host = Fixture::new(&format!("time.sleep(0.3){ECHO}"), "");
    host.activate(1, "https://example.org/a");
    host.activate(2, "https://example.org/b");
    assert_eq!(host.receive(), activated(1, 1));
    assert_eq!(host.receive(), activated(2, 1));
    host.expect_opened("https://example.org/a");
    host.expect_opened("https://example.org/b");
    host.disconnect();
}

#[test]
fn multiple_instances_when_requested() {
    let mut host = Fixture::new(ECHO, "[behavior]\nmultiple_instances = true");
    host.activate(1, "https://example.org/a");
    assert_eq!(host.receive(), activated(1, 1));
    host.expect_opened("https://example.org/a");
    host.activate(2, "https://example.org/b");
    assert_eq!(host.receive(), activated(2, 2));
    host.disconnect();
}

#[test]
fn plugin_crash_is_reported_and_the_host_survives() {
    let mut host = Fixture::new("send({'type': 'ready'})\nos.abort()", "");
    for request in 1..=2 {
        host.activate(request, "https://example.org/a");
        assert_eq!(host.receive(), activated(request, request));
        assert_eq!(
            host.receive(),
            HostToBrowser::PluginExited {
                plugin_id: ID.into(),
                instance_id: request,
                clean: false
            }
        );
    }
    host.disconnect();
}

fn expect_failure(script: &str) {
    let mut host = Fixture::new(script, "");
    host.activate(7, "https://example.org/a");
    match host.receive() {
        HostToBrowser::ActivateFailed { request_id, .. } => assert_eq!(request_id, 7),
        other => panic!("unexpected {other:?}"),
    }
    assert!(matches!(
        host.receive(),
        HostToBrowser::PluginExited { clean: false, .. }
    ));
    host.disconnect();
}

#[test]
fn startup_failures_are_reported() {
    expect_failure("sys.exit(1)");
    expect_failure("time.sleep(60)");
    expect_failure("sys.stdout.buffer.write(b'\\xff' * 64); sys.stdout.flush(); time.sleep(60)");
}

#[test]
fn rejects_unknown_plugins_and_non_web_addresses() {
    let mut host = Fixture::new(ECHO, "");
    host.send(BrowserToHost::Activate {
        request_id: 1,
        plugin_id: "org.example.missing".into(),
        url: "https://example.org/".into(),
    });
    assert!(matches!(
        host.receive(),
        HostToBrowser::ActivateFailed { request_id: 1, .. }
    ));
    host.activate(2, "file:///etc/passwd");
    assert!(matches!(
        host.receive(),
        HostToBrowser::ActivateFailed { request_id: 2, .. }
    ));
    host.disconnect();
}

#[test]
fn plugin_cannot_open_non_web_addresses() {
    let script = r#"
send({"type": "ready"})
send({"type": "openInBrowser", "url": "file:///etc/passwd"})
send({"type": "openInBrowser", "url": "https://example.org/ok"})
read()
"#;
    let mut host = Fixture::new(script, "");
    host.activate(1, "https://example.org/a");
    assert_eq!(host.receive(), activated(1, 1));
    host.expect_opened("https://example.org/ok");
    host.disconnect();
}

#[test]
fn plugin_environment_is_filtered() {
    let script = r#"
send({"type": "ready"})
visible = "yes" if "SECRET_TOKEN" in os.environ else "no"
path = "yes" if "PATH" in os.environ else "no"
send({"type": "openInBrowser", "url": f"https://example.org/{visible}-{path}"})
read()
"#;
    let mut host = Fixture::new(script, "");
    host.activate(1, "https://example.org/a");
    assert_eq!(host.receive(), activated(1, 1));
    host.expect_opened("https://example.org/no-yes");
    host.disconnect();
}

#[test]
fn unresponsive_plugin_is_killed_at_shutdown() {
    let mut host = Fixture::new("send({'type': 'ready'})\ntime.sleep(60)", "");
    host.activate(1, "https://example.org/a");
    assert_eq!(host.receive(), activated(1, 1));
    let start = Instant::now();
    host.disconnect();
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn instance_that_ignores_closing_is_killed() {
    let mut host = Fixture::new("send({'type': 'ready'})\ntime.sleep(60)", "");
    host.activate(1, "https://example.org/a");
    assert_eq!(host.receive(), activated(1, 1));
    host.send(BrowserToHost::CloseInstance { instance_id: 1 });
    // A new request doesn't go to the instance that is about to exit.
    host.activate(2, "https://example.org/b");
    assert_eq!(host.receive(), activated(2, 2));
    assert_eq!(
        host.receive(),
        HostToBrowser::PluginExited {
            plugin_id: ID.into(),
            instance_id: 1,
            clean: false,
        }
    );
    host.send(BrowserToHost::CloseInstance { instance_id: 2 });
    host.disconnect();
}

#[cfg(target_os = "linux")]
#[test]
fn tab_plugin_exchanges_frames_and_events() {
    use hyperfox_plugin_sdk::protocol::{Frame, ViewEvent, FRAME_SLOT_LEN};
    use std::os::unix::fs::FileExt;

    let script = r#"
send({"type": "ready"})
event = read()["event"]
os.pwrite(3, b"PIXELS", 4096 * 4096 * 4)
send({"type": "frame", "slot": 9, "width": 1, "height": 1})
send({"type": "frame", "slot": 0, "width": 5000, "height": 1})
send({"type": "frame", "slot": 1, "width": event["width"], "height": event["height"]})
try:
    os.ftruncate(3, 0)
    sys.exit(1)
except PermissionError:
    pass
assert "DISPLAY" not in os.environ
read()
"#;
    // Without a window, the display server can't weaken the sandbox.
    let mut host = Fixture::with_env(
        script,
        "[behavior]\ndisplay = \"tab\"",
        &[("DISPLAY", ":77")],
    );
    host.activate(1, "https://example.org/a");
    let HostToBrowser::Activated {
        frames: Some(path), ..
    } = host.receive()
    else {
        panic!("no shared memory");
    };
    host.send(BrowserToHost::View {
        instance_id: 1,
        event: ViewEvent::Resize {
            width: 30,
            height: 20,
            scale: 1.0,
        },
    });
    assert_eq!(
        host.receive(),
        HostToBrowser::Frame {
            instance_id: 1,
            frame: Frame {
                slot: 1,
                width: 30,
                height: 20,
            },
        }
    );
    let mut pixels = [0; 6];
    let memory = fs::File::open(path).unwrap();
    memory.read_exact_at(&mut pixels, FRAME_SLOT_LEN).unwrap();
    assert_eq!(&pixels, b"PIXELS");
    host.disconnect();
}

#[test]
fn malformed_browser_message_ends_the_session() {
    let mut host = Fixture::new(ECHO, "");
    use std::io::Write;
    let mut stdin = host.child.stdin.take().unwrap();
    stdin.write_all(&[2, 0, 0, 0, b'{', b'x']).unwrap();
    let mut rest = Vec::new();
    host.child
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut rest)
        .unwrap();
    assert!(rest.is_empty());
    host.child.wait().unwrap();
}

#[cfg(target_os = "linux")]
mod sandbox {
    use super::*;
    use std::net::TcpListener;
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::{SocketAddr, UnixDatagram, UnixListener};

    use hyperfox_plugin_sdk::protocol::Sandbox;

    const PROBE: &str = include_str!("probe.py");

    /// Things outside the sandbox that a plugin might want to reach.
    struct Targets {
        root: tempfile::TempDir,
        victim: Child,
        port: u16,
        _tcp: TcpListener,
        _stream: UnixListener,
        _abstract: UnixListener,
        _datagram: UnixDatagram,
    }

    impl Targets {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            fs::create_dir(root.path().join("secrets")).unwrap();
            fs::write(root.path().join("secrets/secret"), "hunter2").unwrap();
            let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = tcp.local_addr().unwrap().port();
            let name = format!("hyperfox-test-{port}");
            Self {
                victim: Command::new("sleep").arg("60").spawn().unwrap(),
                port,
                _tcp: tcp,
                _stream: UnixListener::bind(root.path().join("stream")).unwrap(),
                _abstract: UnixListener::bind_addr(&SocketAddr::from_abstract_name(name).unwrap())
                    .unwrap(),
                _datagram: UnixDatagram::bind(root.path().join("datagram")).unwrap(),
                root,
            }
        }

        fn args(&self) -> [String; 4] {
            let root = self.root.path().display();
            [
                format!("{root}/secrets"),
                root.to_string(),
                self.port.to_string(),
                self.victim.id().to_string(),
            ]
        }

        /// Returns what a sandboxed plugin managed to do.
        fn attack(&self, manifest: &str, env: &[(&str, &str)], level: Sandbox) -> String {
            let args = serde_json::to_string(&self.args()).unwrap();
            let script = format!(
                r#"
send({{"type": "ready"}})
{PROBE}
result = ",".join(probe({args})[0])
send({{"type": "openInBrowser", "url": "https://example.org/" + result}})
"#
            );
            let mut host = Fixture::with_env(&script, manifest, env);
            host.send(BrowserToHost::Hello {
                protocol_version: PROTOCOL_VERSION,
            });
            match host.receive() {
                HostToBrowser::Hello { plugins, .. } => assert_eq!(plugins[0].sandbox, level),
                other => panic!("unexpected {other:?}"),
            }
            host.activate(1, "https://example.org/a");
            assert_eq!(host.receive(), activated(1, 1));
            let result = match host.receive() {
                HostToBrowser::OpenInBrowser { url, .. } => {
                    url.trim_start_matches("https://example.org/").to_owned()
                }
                other => panic!("unexpected {other:?}"),
            };
            host.disconnect();
            result
        }
    }

    impl Drop for Targets {
        fn drop(&mut self) {
            let _ = self.victim.kill();
            let _ = self.victim.wait();
        }
    }

    #[test]
    fn the_probe_works_outside_the_sandbox() {
        let output = Command::new("python3")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/probe.py"))
            .args(Targets::new().args())
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), "\n", "{output:?}");
    }

    #[test]
    fn plugin_cannot_reach_anything_by_default() {
        assert_eq!(Targets::new().attack("", &[], Sandbox::Full), "");
    }

    #[test]
    fn network_permission_only_opens_the_network() {
        let manifest = "[permissions]\nrequired = [\"network\"]";
        assert_eq!(
            Targets::new().attack(manifest, &[], Sandbox::Full),
            "tcp,udp"
        );
    }

    #[test]
    fn x11_is_reported_and_only_opens_unix_sockets() {
        // The kernel limits those with a path to the display's since Landlock ABI 9.
        let result = Targets::new().attack("", &[("DISPLAY", ":77")], Sandbox::Partial);
        assert!(
            ["abstract", "unix,abstract"].contains(&result.as_str()),
            "{result}"
        );
    }

    #[test]
    fn plugin_can_use_its_own_directories() {
        let script = r#"
import subprocess
data = init["dataDir"]
os.makedirs(os.path.join(data, "a"))
with open(os.path.join(data, "a", "new"), "w") as f:
    f.write("kept")
    os.fchmod(f.fileno(), 0o600)
os.rename(os.path.join(data, "a", "new"), os.path.join(data, "file"))
assert os.environ["HOME"] == os.environ["TMPDIR"] == data
subprocess.run(["true"], check=True)
open("plugin.toml").read()
assert not os.path.exists("/proc/self/fd/9")
try:
    open("plugin.toml", "a")
    sys.exit(1)
except PermissionError:
    pass
send({"type": "ready"})
read()
"#;
        let mut host = Fixture::new(script, "");
        host.activate(1, "https://example.org/a");
        assert_eq!(host.receive(), activated(1, 1));
        let root = host.disconnect();
        let file = root.path().join("data").join(ID).join("file");
        assert_eq!(fs::read_to_string(file).unwrap(), "kept");
    }
}
