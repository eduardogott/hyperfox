/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Launches and supervises plugin processes on behalf of the browser.

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::thread;
use std::time::{Duration, Instant};

use hyperfox_plugin_sdk::protocol::{
    read_message, write_message, BrowserToHost, HostToBrowser, HostToPlugin, Initialize,
    Permission, PluginToHost, RejectedPlugin, Sandbox, PROTOCOL_VERSION,
};
use url::Url;

use crate::manifest::{Plugin, MANIFEST_NAME};
use crate::sandbox::{self, Policy};

const EXIT_GRACE: Duration = Duration::from_millis(250);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);
const PLUGIN_QUEUE_LEN: usize = 32;

/// Everything else in the browser's environment is withheld from plugins. The
/// sandbox withholds more.
const FORWARDED_ENV: &[&str] = &[
    "DBUS_SESSION_BUS_ADDRESS",
    "DISPLAY",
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
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
];
const FORWARDED_ENV_PREFIXES: &[&str] = &["LC_", "XDG_"];

pub struct Config {
    pub plugin_dirs: Vec<PathBuf>,
    pub data_dir: PathBuf,
    pub startup_timeout: Duration,
}

enum Event {
    Browser(BrowserToHost),
    BrowserClosed,
    Plugin(u64, PluginToHost),
    PluginClosed(u64),
}

struct Instance {
    plugin_id: String,
    child: Child,
    queue: SyncSender<HostToPlugin>,
    /// Set until the plugin reports that it is ready.
    starting: Option<Starting>,
}

struct Starting {
    deadline: Instant,
    requests: Vec<u64>,
}

pub struct Host {
    config: Config,
    sandbox: Sandbox,
    plugins: BTreeMap<String, Plugin>,
    rejected: Vec<RejectedPlugin>,
    instances: BTreeMap<u64, Instance>,
    next_instance_id: u64,
    events: Sender<Event>,
    inbox: Receiver<Event>,
}

impl Host {
    pub fn new(config: Config) -> Self {
        let (events, inbox) = mpsc::channel();
        let (plugins, rejected) = discover(&config.plugin_dirs);
        Self {
            config,
            sandbox: sandbox::detect(),
            plugins,
            rejected,
            instances: BTreeMap::new(),
            next_instance_id: 1,
            events,
            inbox,
        }
    }

    /// Serves the browser on stdin and stdout until it disconnects.
    pub fn run(mut self) -> io::Result<()> {
        let events = self.events.clone();
        thread::spawn(move || {
            let mut stdin = io::stdin();
            loop {
                let event = match read_message(&mut stdin) {
                    Ok(Some(message)) => Event::Browser(message),
                    Ok(None) => Event::BrowserClosed,
                    Err(e) => {
                        eprintln!("hyperfox-host: bad message from browser: {e}");
                        Event::BrowserClosed
                    }
                };
                let done = matches!(event, Event::BrowserClosed);
                if events.send(event).is_err() || done {
                    break;
                }
            }
        });

        let result = loop {
            let handled = match self.next_event() {
                Some(Event::Browser(message)) => self.on_browser_message(message),
                Some(Event::BrowserClosed) => break Ok(()),
                Some(Event::Plugin(id, message)) => self.on_plugin_message(id, message),
                Some(Event::PluginClosed(id)) => self.on_plugin_closed(id),
                None => self.expire_starting(),
            };
            if let Err(e) = handled {
                break Err(e);
            }
        };
        self.shut_down();
        result
    }

    /// Returns `None` when a starting plugin's deadline passes first.
    fn next_event(&self) -> Option<Event> {
        let deadline = self
            .instances
            .values()
            .filter_map(|i| Some(i.starting.as_ref()?.deadline))
            .min();
        match deadline {
            // `self.events` keeps the channel connected.
            None => Some(self.inbox.recv().unwrap()),
            Some(deadline) => {
                let timeout = deadline.saturating_duration_since(Instant::now());
                match self.inbox.recv_timeout(timeout) {
                    Ok(event) => Some(event),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => unreachable!(),
                }
            }
        }
    }

    fn send(&self, message: HostToBrowser) -> io::Result<()> {
        write_message(&mut io::stdout(), &message)
    }

    fn on_browser_message(&mut self, message: BrowserToHost) -> io::Result<()> {
        match message {
            BrowserToHost::Hello { protocol_version } => {
                if protocol_version != PROTOCOL_VERSION {
                    return Err(io::Error::other("browser uses another protocol version"));
                }
                self.send(HostToBrowser::Hello {
                    protocol_version: PROTOCOL_VERSION,
                    host_version: env!("CARGO_PKG_VERSION").into(),
                    sandbox: self.sandbox,
                    plugins: self.plugins.values().map(|p| p.info.clone()).collect(),
                    rejected: self.rejected.clone(),
                })
            }
            BrowserToHost::Activate {
                request_id,
                plugin_id,
                url,
            } => match self.activate(request_id, &plugin_id, url) {
                Ok(Some(instance_id)) => self.send(HostToBrowser::Activated {
                    request_id,
                    instance_id,
                }),
                Ok(None) => Ok(()),
                Err(message) => self.send(HostToBrowser::ActivateFailed {
                    request_id,
                    message,
                }),
            },
            BrowserToHost::Close { plugin_id } => {
                for instance in self.instances.values() {
                    if instance.plugin_id == plugin_id {
                        let _ = instance.queue.try_send(HostToPlugin::Shutdown);
                    }
                }
                Ok(())
            }
        }
    }

    /// Returns the instance that took the address, or `None` when the reply has
    /// to wait for a starting instance.
    fn activate(
        &mut self,
        request_id: u64,
        plugin_id: &str,
        url: String,
    ) -> Result<Option<u64>, String> {
        let plugin = self.plugins.get(plugin_id).ok_or("unknown plugin")?;
        if !is_web_url(&url) {
            return Err("invalid address".into());
        }
        if !plugin.multiple_instances {
            if let Some((id, instance)) = self
                .instances
                .iter_mut()
                .find(|(_, i)| i.plugin_id == plugin_id)
            {
                instance
                    .queue
                    .try_send(HostToPlugin::OpenUrl { url })
                    .map_err(|_| "plugin is not responding")?;
                return Ok(match &mut instance.starting {
                    Some(starting) => {
                        starting.requests.push(request_id);
                        None
                    }
                    None => Some(*id),
                });
            }
        }
        self.launch(request_id, plugin_id, url)
            .map_err(|e| format!("cannot start plugin: {e}"))?;
        Ok(None)
    }

    fn launch(&mut self, request_id: u64, plugin_id: &str, url: String) -> io::Result<()> {
        let plugin = &self.plugins[plugin_id];
        let data_dir = self.config.data_dir.join(plugin_id);
        std::fs::create_dir_all(&data_dir)?;

        let mut child = sandbox::command(&Policy {
            sandbox: self.sandbox,
            executable: &plugin.executable,
            directory: &plugin.directory,
            data_dir: &data_dir,
            network: plugin.info.permissions.contains(&Permission::Network),
        })?
        .current_dir(&plugin.directory)
        .env_clear()
        .envs(std::env::vars_os().filter(|(name, _)| is_forwarded_env(&name.to_string_lossy())))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;

        let id = self.next_instance_id;
        self.next_instance_id += 1;

        let mut stdin = child.stdin.take().unwrap();
        let (queue, outgoing) = mpsc::sync_channel::<HostToPlugin>(PLUGIN_QUEUE_LEN);
        thread::spawn(move || {
            for message in outgoing {
                if write_message(&mut stdin, &message).is_err() {
                    break;
                }
            }
        });

        let mut stdout = child.stdout.take().unwrap();
        let events = self.events.clone();
        thread::spawn(move || {
            loop {
                match read_message(&mut stdout) {
                    Ok(Some(message)) => {
                        if events.send(Event::Plugin(id, message)).is_err() {
                            return;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        eprintln!("hyperfox-host: bad message from instance {id}: {e}");
                        break;
                    }
                }
            }
            let _ = events.send(Event::PluginClosed(id));
        });

        // The queue is empty, so this cannot fail unless the writer is gone,
        // which `PluginClosed` reports.
        let _ = queue.try_send(HostToPlugin::Initialize(Initialize {
            protocol_version: PROTOCOL_VERSION,
            plugin_id: plugin_id.into(),
            instance_id: id,
            data_dir: data_dir.to_string_lossy().into_owned(),
            url,
        }));
        self.instances.insert(
            id,
            Instance {
                plugin_id: plugin_id.into(),
                child,
                queue,
                starting: Some(Starting {
                    deadline: Instant::now() + self.config.startup_timeout,
                    requests: vec![request_id],
                }),
            },
        );
        Ok(())
    }

    fn on_plugin_message(&mut self, id: u64, message: PluginToHost) -> io::Result<()> {
        let Some(instance) = self.instances.get_mut(&id) else {
            return Ok(());
        };
        match message {
            PluginToHost::Ready => {
                let requests = instance.starting.take().map(|s| s.requests);
                for request_id in requests.unwrap_or_default() {
                    self.send(HostToBrowser::Activated {
                        request_id,
                        instance_id: id,
                    })?;
                }
                Ok(())
            }
            PluginToHost::OpenInBrowser { url } => {
                if !is_web_url(&url) {
                    eprintln!("hyperfox-host: instance {id} asked for an invalid address");
                    return Ok(());
                }
                let plugin_id = instance.plugin_id.clone();
                self.send(HostToBrowser::OpenInBrowser { plugin_id, url })
            }
        }
    }

    fn on_plugin_closed(&mut self, id: u64) -> io::Result<()> {
        let Some(mut instance) = self.instances.remove(&id) else {
            return Ok(());
        };
        let clean = reap(&mut instance.child, EXIT_GRACE);
        if let Some(starting) = instance.starting {
            for request_id in starting.requests {
                self.send(HostToBrowser::ActivateFailed {
                    request_id,
                    message: "plugin exited while starting".into(),
                })?;
            }
        }
        self.send(HostToBrowser::PluginExited {
            plugin_id: instance.plugin_id,
            instance_id: id,
            clean,
        })
    }

    fn expire_starting(&mut self) -> io::Result<()> {
        let now = Instant::now();
        for (id, instance) in &mut self.instances {
            if instance
                .starting
                .as_ref()
                .is_some_and(|s| s.deadline <= now)
            {
                eprintln!("hyperfox-host: instance {id} did not start in time");
                let _ = instance.child.kill();
            }
        }
        let expired: Vec<u64> = self
            .instances
            .iter()
            .filter(|(_, i)| i.starting.as_ref().is_some_and(|s| s.deadline <= now))
            .map(|(id, _)| *id)
            .collect();
        expired
            .into_iter()
            .try_for_each(|id| self.on_plugin_closed(id))
    }

    fn shut_down(&mut self) {
        let mut children = Vec::new();
        for (_, instance) in std::mem::take(&mut self.instances) {
            // Dropping the queue afterwards closes the plugin's stdin.
            let _ = instance.queue.try_send(HostToPlugin::Shutdown);
            children.push(instance.child);
        }
        let deadline = Instant::now() + SHUTDOWN_GRACE;
        for mut child in children {
            reap(
                &mut child,
                deadline.saturating_duration_since(Instant::now()),
            );
        }
    }
}

/// Waits up to `grace` for the process to exit, then kills it. Returns whether
/// it exited successfully by itself.
fn reap(child: &mut Child, grace: Duration) -> bool {
    let deadline = Instant::now() + grace;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn discover(plugin_dirs: &[PathBuf]) -> (BTreeMap<String, Plugin>, Vec<RejectedPlugin>) {
    let mut plugins = BTreeMap::new();
    let mut rejected = Vec::new();
    for dir in plugin_dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if !path.join(MANIFEST_NAME).is_file() {
                continue;
            }
            let outcome = Plugin::load(&path).and_then(|plugin| {
                if plugins.contains_key(&plugin.info.id) {
                    return Err("another plugin with this id is already installed".into());
                }
                plugins.insert(plugin.info.id.clone(), plugin);
                Ok(())
            });
            if let Err(reason) = outcome {
                let directory = path.file_name().unwrap_or_default().to_string_lossy();
                rejected.push(RejectedPlugin {
                    directory: directory.into_owned(),
                    reason,
                });
            }
        }
    }
    (plugins, rejected)
}

fn is_web_url(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

fn is_forwarded_env(name: &str) -> bool {
    FORWARDED_ENV.iter().any(|n| name.eq_ignore_ascii_case(n))
        || FORWARDED_ENV_PREFIXES.iter().any(|p| name.starts_with(p))
}
