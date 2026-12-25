/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

//! Parsing and validation of `plugin.toml`. Manifests are untrusted input.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Read;
use std::net::Ipv4Addr;
use std::path::{Component, Path, PathBuf};

use hyperfox_plugin_sdk::protocol::{Display, Permission, PluginInfo, PROTOCOL_VERSION};
use serde::Deserialize;

use crate::sandbox;

pub const MANIFEST_NAME: &str = "plugin.toml";
const MANIFEST_VERSION: u32 = 1;
const MAX_MANIFEST_LEN: u64 = 64 * 1024;
const MAX_HANDLERS: usize = 32;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawManifest {
    manifest_version: u32,
    plugin: RawPlugin,
    api: RawApi,
    /// Keyed by `<os>-<arch>`, e.g. `linux-x86_64`.
    executable: BTreeMap<String, String>,
    handlers: Vec<RawHandler>,
    #[serde(default)]
    permissions: RawPermissions,
    #[serde(default)]
    behavior: RawBehavior,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPlugin {
    id: String,
    name: String,
    version: semver::Version,
    #[serde(default)]
    description: String,
    #[serde(default, rename = "authors")]
    _authors: Vec<String>,
    #[serde(default, rename = "license")]
    _license: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawApi {
    min: u32,
    max: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawHandler {
    #[serde(rename = "match")]
    pattern: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawPermissions {
    required: Vec<Permission>,
    optional: Vec<Permission>,
}

/// The rest exist in the manifest format, but nothing can grant them yet.
const SUPPORTED_PERMISSIONS: &[Permission] = &[Permission::Clipboard, Permission::Network];

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RawBehavior {
    display: Display,
    multiple_instances: bool,
}

#[derive(Debug)]
pub struct Plugin {
    pub info: PluginInfo,
    pub directory: PathBuf,
    pub executable: PathBuf,
    pub multiple_instances: bool,
}

impl Plugin {
    /// Loads the plugin installed in `directory`, whose name must be the
    /// plugin's identifier.
    pub fn load(directory: &Path) -> Result<Self, String> {
        let directory = directory.canonicalize().map_err(|e| e.to_string())?;
        let mut text = String::new();
        File::open(directory.join(MANIFEST_NAME))
            .and_then(|f| f.take(MAX_MANIFEST_LEN + 1).read_to_string(&mut text))
            .map_err(|e| format!("cannot read {MANIFEST_NAME}: {e}"))?;
        if text.len() as u64 > MAX_MANIFEST_LEN {
            return Err("manifest is too large".into());
        }
        let raw: RawManifest = toml::from_str(&text).map_err(|e| e.message().to_string())?;
        validate(&raw)?;

        if directory.file_name().and_then(|n| n.to_str()) != Some(&raw.plugin.id) {
            return Err("directory name does not match the plugin id".into());
        }
        let platform = platform_key();
        let relative = raw
            .executable
            .get(&platform)
            .ok_or_else(|| format!("no executable for {platform}"))?;
        let executable = directory
            .join(relative)
            .canonicalize()
            .map_err(|e| format!("cannot find executable: {e}"))?;
        if !executable.starts_with(&directory) || !executable.is_file() {
            return Err("executable is not a file inside the plugin directory".into());
        }

        let mut permissions = raw.permissions.required;
        permissions.extend(raw.permissions.optional);
        permissions.retain(|p| SUPPORTED_PERMISSIONS.contains(p));
        permissions.sort();
        permissions.dedup();

        Ok(Self {
            info: PluginInfo {
                id: raw.plugin.id,
                name: raw.plugin.name,
                version: raw.plugin.version.to_string(),
                description: raw.plugin.description,
                matches: raw.handlers.into_iter().map(|h| h.pattern).collect(),
                permissions,
                display: raw.behavior.display,
                sandbox: sandbox::detect(raw.behavior.display),
            },
            directory,
            executable,
            multiple_instances: raw.behavior.multiple_instances,
        })
    }
}

pub fn platform_key() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

fn validate(raw: &RawManifest) -> Result<(), String> {
    if raw.manifest_version != MANIFEST_VERSION {
        return Err(format!(
            "unsupported manifest_version {}",
            raw.manifest_version
        ));
    }
    if !is_valid_id(&raw.plugin.id) {
        return Err("invalid plugin id".into());
    }
    if raw.plugin.name.trim().is_empty() || !is_display_text(&raw.plugin.name, 64) {
        return Err("invalid plugin name".into());
    }
    if !is_display_text(&raw.plugin.description, 256) {
        return Err("invalid plugin description".into());
    }
    if !(raw.api.min..=raw.api.max).contains(&PROTOCOL_VERSION) {
        return Err(format!(
            "needs host API {}..={}, this host provides {PROTOCOL_VERSION}",
            raw.api.min, raw.api.max
        ));
    }
    if let Some(permission) = raw
        .permissions
        .required
        .iter()
        .find(|p| !SUPPORTED_PERMISSIONS.contains(p))
    {
        return Err(format!(
            "needs the permission {permission:?}, which is not supported yet"
        ));
    }
    if raw.behavior.display == Display::Tab && !cfg!(target_os = "linux") {
        return Err("plugins shown in a tab are only supported on Linux".into());
    }
    for path in raw.executable.values() {
        let mut components = Path::new(path).components().peekable();
        if components.peek().is_none() || !components.all(|c| matches!(c, Component::Normal(_))) {
            return Err("executable must be a relative path without '..'".into());
        }
    }
    if raw.handlers.is_empty() || raw.handlers.len() > MAX_HANDLERS {
        return Err(format!(
            "between 1 and {MAX_HANDLERS} handlers are required"
        ));
    }
    for handler in &raw.handlers {
        validate_match(&handler.pattern)
            .map_err(|e| format!("invalid match {:?}: {e}", handler.pattern))?;
    }
    Ok(())
}

/// Reverse-DNS style, lowercase: also safe as a directory name everywhere.
fn is_valid_id(id: &str) -> bool {
    id.len() <= 128 && id.split('.').count() >= 2 && id.split('.').all(is_dns_label)
}

fn is_dns_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 63
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !label.starts_with('-')
        && !label.ends_with('-')
}

/// Rejects control characters and the bidi controls that could disguise a name
/// in browser UI.
fn is_display_text(text: &str, max_chars: usize) -> bool {
    text.chars().count() <= max_chars
        && !text.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

/// Accepts a subset of WebExtension match patterns: `https` only, no port, and
/// at least two labels in the host. The browser rejects public suffixes such as
/// `*.co.uk`, which needs the suffix list.
fn validate_match(pattern: &str) -> Result<(), &'static str> {
    let rest = pattern
        .strip_prefix("https://")
        .ok_or("only https is supported")?;
    let slash = rest.find('/').ok_or("missing path")?;
    let (host, path) = rest.split_at(slash);
    let host = host.strip_prefix("*.").unwrap_or(host);
    if host.len() > 253 || host.split('.').count() < 2 || !host.split('.').all(is_dns_label) {
        return Err("host must be a lowercase domain, optionally prefixed with '*.'");
    }
    if host.parse::<Ipv4Addr>().is_ok() {
        return Err("host must not be an IP address");
    }
    if path.len() > 1024 || !path.bytes().all(|b| b.is_ascii_graphic() && b != b'#') {
        return Err("path contains unsupported characters");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const ID: &str = "org.example.demo";

    fn manifest() -> String {
        format!(
            r#"
manifest_version = 1
[plugin]
id = "{ID}"
name = "Demo"
version = "1.2.3"
[api]
min = 1
max = 1
[executable]
{} = "bin/demo"
[[handlers]]
match = "https://example.org/*"
"#,
            platform_key()
        )
    }

    fn load(text: &str) -> Result<Plugin, String> {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join(ID);
        fs::create_dir_all(directory.join("bin")).unwrap();
        fs::write(directory.join("bin/demo"), "").unwrap();
        fs::write(root.path().join("outside"), "").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("../../outside", directory.join("bin/link")).unwrap();
        fs::write(directory.join(MANIFEST_NAME), text).unwrap();
        Plugin::load(&directory)
    }

    #[test]
    fn loads_valid_manifest() {
        let plugin = load(&manifest()).unwrap();
        assert_eq!(plugin.info.id, ID);
        assert_eq!(plugin.info.matches, ["https://example.org/*"]);
        assert!(!plugin.multiple_instances);
    }

    #[test]
    fn rejects_bad_fields() {
        for (from, to) in [
            ("manifest_version = 1", "manifest_version = 2"),
            (ID, "org.example.other"),
            (ID, "../evil"),
            (ID, "nodots"),
            ("\"Demo\"", "\"\""),
            ("\"Demo\"", "\"a\\u202eb\""),
            ("1.2.3", "one"),
            ("min = 1\nmax = 1", "min = 2\nmax = 3"),
            ("bin/demo", "/bin/sh"),
            ("bin/demo", "../../outside"),
            ("bin/demo", ""),
            ("bin/demo", "bin/missing"),
            ("bin/demo", "bin"),
            ("name = ", "surprise = 1\nname = "),
        ] {
            let text = manifest().replacen(from, to, 1);
            assert_ne!(text, manifest());
            assert!(load(&text).is_err(), "accepted {to:?} for {from:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlink_escaping_the_plugin() {
        let error = load(&manifest().replace("bin/demo", "bin/link")).unwrap_err();
        assert!(error.contains("inside the plugin directory"), "{error}");
    }

    #[test]
    fn rejects_unknown_permission() {
        let ok = manifest() + "[permissions]\nrequired = [\"network\"]\n";
        assert!(load(&ok).is_ok());
        assert!(load(&ok.replace("network", "everything")).is_err());
    }

    #[test]
    fn permissions_that_cannot_be_granted() {
        let required = manifest() + "[permissions]\nrequired = [\"camera\"]\n";
        assert!(load(&required).unwrap_err().contains("not supported"));
        let optional =
            manifest() + "[permissions]\nrequired = [\"network\"]\noptional = [\"camera\"]\n";
        assert_eq!(
            load(&optional).unwrap().info.permissions,
            [Permission::Network]
        );
    }

    #[test]
    fn match_patterns() {
        for good in [
            "https://example.org/*",
            "https://*.example.org/app/*",
            "https://xn--bcher-kva.example/",
        ] {
            assert_eq!(validate_match(good), Ok(()), "{good}");
        }
        for bad in [
            "<all_urls>",
            "*://example.org/*",
            "http://example.org/*",
            "https://*/*",
            "https://*.com/*",
            "https://example.org",
            "https://example.org:8443/*",
            "https://user@example.org/*",
            "https://Example.org/*",
            "https://ex*mple.org/*",
            "https://127.0.0.1/*",
            "https://example.org/#*",
            "https://example.org/a b",
        ] {
            assert!(validate_match(bad).is_err(), "{bad}");
        }
    }
}
