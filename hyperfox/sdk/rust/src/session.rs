/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

use std::io::{self, Stdout};
use std::sync::Mutex;
use std::thread;

use crate::protocol::{
    read_message, write_message, Frame, HostToPlugin, Initialize, PluginToHost, ViewEvent,
    MAX_MESSAGE_LEN, PROTOCOL_VERSION,
};

#[derive(Clone, Debug, PartialEq)]
pub enum HostEvent {
    /// Something happened to the tab that shows this plugin.
    View(ViewEvent),
    /// Save state and exit. Also delivered when the host disappears.
    Shutdown,
}

/// A plugin's connection to the host, over stdin and stdout. Nothing else in
/// the plugin may write to stdout; use stderr for logging.
pub struct Session {
    init: Initialize,
    stdout: Mutex<Stdout>,
}

impl Session {
    /// Waits for the host's `initialize` message, then delivers later events to
    /// `on_event` from a background thread.
    pub fn start(mut on_event: impl FnMut(HostEvent) + Send + 'static) -> io::Result<Self> {
        let mut stdin = io::stdin();
        let init = match read_message(&mut stdin)? {
            Some(HostToPlugin::Initialize(init)) => init,
            _ => return Err(io::Error::other("expected an initialize message")),
        };
        if init.protocol_version != PROTOCOL_VERSION {
            return Err(io::Error::other("unsupported protocol version"));
        }
        thread::spawn(move || loop {
            match read_message(&mut stdin) {
                Ok(Some(HostToPlugin::View { event })) => on_event(HostEvent::View(event)),
                Ok(Some(HostToPlugin::Initialize(_))) => {}
                Ok(Some(HostToPlugin::Shutdown) | None) | Err(_) => {
                    on_event(HostEvent::Shutdown);
                    break;
                }
            }
        });
        Ok(Self {
            init,
            stdout: Mutex::new(io::stdout()),
        })
    }

    pub fn init(&self) -> &Initialize {
        &self.init
    }

    /// Tells the host that the interface is up. Must be sent within the host's
    /// startup timeout.
    pub fn ready(&self) -> io::Result<()> {
        self.send(&PluginToHost::Ready)
    }

    /// Asks the browser to show an http(s) address as a normal web page.
    pub fn open_in_browser(&self, url: &str) -> io::Result<()> {
        self.send(&PluginToHost::OpenInBrowser { url: url.into() })
    }

    /// Changes the mouse pointer over the plugin's tab to a CSS cursor.
    pub fn set_cursor(&self, name: &str) -> io::Result<()> {
        self.send(&PluginToHost::Cursor { name: name.into() })
    }

    /// Puts text on the clipboard. The browser only allows it shortly after the
    /// user did something in the plugin.
    pub fn copy(&self, text: &str) -> io::Result<()> {
        // JSON takes up to six bytes for one.
        const MAX_LEN: usize = MAX_MESSAGE_LEN / 8;
        let mut rest = text;
        loop {
            let (part, more) = rest.split_at(rest.floor_char_boundary(MAX_LEN));
            self.send(&PluginToHost::Copy {
                text: part.into(),
                done: more.is_empty(),
            })?;
            if more.is_empty() {
                return Ok(());
            }
            rest = more;
        }
    }

    pub(crate) fn send_frame(&self, frame: Frame) -> io::Result<()> {
        self.send(&PluginToHost::Frame(frame))
    }

    fn send(&self, message: &PluginToHost) -> io::Result<()> {
        write_message(&mut *self.stdout.lock().unwrap(), message)
    }
}
