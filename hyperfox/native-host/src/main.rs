/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Native plugin host. Started by the browser, which owns its stdin and stdout.

mod frames;
mod host;
mod manifest;
mod sandbox;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use host::{Config, Host};

const USAGE: &str =
    "usage: hyperfox-host --data-dir DIR [--plugin-dir DIR]... [--startup-timeout-ms N]";

fn parse_args(mut args: impl Iterator<Item = std::ffi::OsString>) -> Option<Config> {
    let mut plugin_dirs = Vec::new();
    let mut data_dir = None;
    let mut startup_timeout = Duration::from_secs(10);
    while let Some(arg) = args.next() {
        let value = args.next()?;
        match arg.to_str()? {
            "--plugin-dir" => plugin_dirs.push(PathBuf::from(value)),
            "--data-dir" => data_dir = Some(PathBuf::from(value)),
            "--startup-timeout-ms" => {
                startup_timeout = Duration::from_millis(value.to_str()?.parse().ok()?)
            }
            _ => return None,
        }
    }
    Some(Config {
        plugin_dirs,
        data_dir: data_dir?,
        startup_timeout,
    })
}

fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    if std::env::args_os().nth(1).as_deref() == Some(sandbox::LAUNCH_FLAG.as_ref()) {
        if let Err(e) = sandbox::launch(std::env::args_os().skip(2).collect()) {
            eprintln!("hyperfox-host: cannot start a plugin: {e}");
        }
        return ExitCode::FAILURE;
    }
    let Some(config) = parse_args(std::env::args_os().skip(1)) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match Host::new(config).run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hyperfox-host: {e}");
            ExitCode::FAILURE
        }
    }
}
