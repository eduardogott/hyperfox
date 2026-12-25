/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Message types and framing shared by the host, the browser and plugins.

use std::io::{self, Read, Write};

use serde::{de::DeserializeOwned, Deserialize, Serialize};

pub const PROTOCOL_VERSION: u32 = 1;

/// Upper bound on one message body, enforced on both read and write.
pub const MAX_MESSAGE_LEN: usize = 1024 * 1024;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HostToPlugin {
    Initialize(Initialize),
    OpenUrl {
        url: String,
    },
    /// Only for plugins shown in a tab.
    View {
        event: ViewEvent,
    },
    Shutdown,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Initialize {
    pub protocol_version: u32,
    pub plugin_id: String,
    pub instance_id: u64,
    /// Directory reserved for this plugin's persistent state.
    pub data_dir: String,
    /// The address the user navigated to.
    pub url: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PluginToHost {
    Ready,
    OpenInBrowser {
        url: String,
    },
    /// A finished picture in the shared memory. See [`ViewEvent::FrameShown`].
    Frame(Frame),
    /// A CSS cursor name.
    Cursor {
        name: String,
    },
}

/// File descriptor of the shared memory in plugins shown in a tab.
pub const FRAMES_FD: i32 = 3;
pub const MAX_VIEW_SIZE: u32 = 4096;
pub const FRAME_SLOTS: u32 = 2;
/// Distance between the slots of the shared memory, in bytes.
pub const FRAME_SLOT_LEN: u64 = MAX_VIEW_SIZE as u64 * MAX_VIEW_SIZE as u64 * 4;

/// The slot starts with `height` rows of `width` RGBA pixels.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Frame {
    pub slot: u32,
    pub width: u32,
    pub height: u32,
}

impl Frame {
    pub fn is_valid(&self) -> bool {
        let sizes = 1..=MAX_VIEW_SIZE;
        self.slot < FRAME_SLOTS && sizes.contains(&self.width) && sizes.contains(&self.height)
    }
}

/// What happens to the part of a tab that shows a plugin. Positions and sizes
/// are in physical pixels.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ViewEvent {
    /// Always first. The plugin has to answer with a frame.
    Resize {
        width: u32,
        height: u32,
        scale: f64,
    },
    /// The last frame was shown, and the plugin may send another.
    FrameShown,
    Focus {
        focused: bool,
    },
    PointerMove {
        x: f64,
        y: f64,
    },
    PointerLeave,
    PointerButton {
        x: f64,
        y: f64,
        button: PointerButton,
        pressed: bool,
    },
    Wheel {
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
    },
    /// `key` is the DOM's `KeyboardEvent.key`. Don't insert text because of it:
    /// that comes as `Text`, after input methods and dead keys.
    Key {
        key: String,
        pressed: bool,
        repeat: bool,
        ctrl: bool,
        shift: bool,
        alt: bool,
        meta: bool,
    },
    Text {
        text: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PointerButton {
    Primary,
    Middle,
    Secondary,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum BrowserToHost {
    Hello {
        protocol_version: u32,
    },
    Activate {
        request_id: u64,
        plugin_id: String,
        url: String,
    },
    Close {
        plugin_id: String,
    },
    CloseInstance {
        instance_id: u64,
    },
    View {
        instance_id: u64,
        event: ViewEvent,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HostToBrowser {
    Hello {
        protocol_version: u32,
        host_version: String,
        plugins: Vec<PluginInfo>,
        rejected: Vec<RejectedPlugin>,
    },
    Activated {
        request_id: u64,
        instance_id: u64,
        /// Path of the shared memory, for a plugin shown in a tab.
        #[serde(skip_serializing_if = "Option::is_none")]
        frames: Option<String>,
    },
    ActivateFailed {
        request_id: u64,
        message: String,
    },
    OpenInBrowser {
        plugin_id: String,
        instance_id: u64,
        url: String,
    },
    Frame {
        instance_id: u64,
        #[serde(flatten)]
        frame: Frame,
    },
    Cursor {
        instance_id: u64,
        name: String,
    },
    PluginExited {
        plugin_id: String,
        instance_id: u64,
        /// False when the process crashed, was killed or returned non-zero.
        clean: bool,
    },
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub matches: Vec<String>,
    /// Those the plugin asks for and the host can grant.
    pub permissions: Vec<Permission>,
    pub display: Display,
    pub sandbox: Sandbox,
}

/// Where a plugin's interface appears.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Display {
    /// Windows of its own.
    #[default]
    Window,
    /// The tab the address was opened in, which gets an instance to itself.
    Tab,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Permission {
    Audio,
    Camera,
    Clipboard,
    Filesystem,
    Microphone,
    Network,
    Notifications,
}

/// How well a plugin is isolated on this system.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Sandbox {
    None,
    /// The display server still lets plugins observe and control other windows.
    Partial,
    Full,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RejectedPlugin {
    pub directory: String,
    pub reason: String,
}

/// Reads one message. `Ok(None)` means the peer closed the stream cleanly,
/// between messages.
pub fn read_message<T: DeserializeOwned>(reader: &mut impl Read) -> io::Result<Option<T>> {
    let mut header = [0u8; 4];
    let first = loop {
        match reader.read(&mut header[..1]) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            other => break other?,
        }
    };
    if first == 0 {
        return Ok(None);
    }
    reader.read_exact(&mut header[1..])?;
    let len = u32::from_le_bytes(header) as usize;
    if len > MAX_MESSAGE_LEN {
        return Err(invalid(format!("message of {len} bytes exceeds the limit")));
    }
    let mut body = vec![0; len];
    reader.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|e| invalid(e.to_string()))
}

pub fn write_message(writer: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    let body = serde_json::to_vec(message)?;
    if body.len() > MAX_MESSAGE_LEN {
        return Err(invalid("outgoing message exceeds the limit".into()));
    }
    let mut frame = Vec::with_capacity(4 + body.len());
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(&body);
    writer.write_all(&frame)?;
    writer.flush()
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_clean_eof() {
        let message = HostToPlugin::OpenUrl {
            url: "https://example.org/é".into(),
        };
        let mut buffer = Vec::new();
        write_message(&mut buffer, &message).unwrap();
        let mut reader = buffer.as_slice();
        assert_eq!(read_message(&mut reader).unwrap(), Some(message));
        assert_eq!(read_message::<HostToPlugin>(&mut reader).unwrap(), None);
    }

    #[test]
    fn wire_names_are_camel_case() {
        let json = serde_json::to_string(&BrowserToHost::Activate {
            request_id: 1,
            plugin_id: "a.b".into(),
            url: "u".into(),
        })
        .unwrap();
        assert_eq!(
            json,
            r#"{"type":"activate","requestId":1,"pluginId":"a.b","url":"u"}"#
        );
    }

    #[test]
    fn rejects_oversized_length_without_allocating() {
        let mut reader = &u32::MAX.to_le_bytes()[..];
        assert!(read_message::<PluginToHost>(&mut reader).is_err());
    }

    #[test]
    fn rejects_truncated_and_malformed_messages() {
        let mut truncated = &[1u8, 0][..];
        assert!(read_message::<PluginToHost>(&mut truncated).is_err());
        let mut malformed = &[2u8, 0, 0, 0, b'{', b'x'][..];
        assert!(read_message::<PluginToHost>(&mut malformed).is_err());
    }
}
