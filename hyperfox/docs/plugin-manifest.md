# Plugin manifest

A plugin is a directory named after its identifier that contains `plugin.toml`:

```
org.example.notes/
  plugin.toml
  bin/notes
```

The browser looks in `native-plugins/` next to its executable and in the directory
named by the `hyperfox.plugins.extraDir` preference.

```toml
manifest_version = 1

[plugin]
id = "org.example.notes"
name = "Example Notes"
version = "1.2.0"
description = "Local-first notes."   # optional
authors = ["Jane Doe"]               # optional
license = "MPL-2.0"                  # optional

[api]                                # protocol versions it supports, inclusive
min = 1
max = 1

[executable]                         # <os>-<arch>, relative to this directory
linux-x86_64 = "bin/notes"
windows-x86_64 = "bin/notes.exe"

[[handlers]]
match = "https://notes.example.org/*"

[permissions]                        # optional
required = ["network"]
optional = ["notifications"]

[behavior]                           # optional
display = "window"                   # or "tab"
multiple_instances = false
```

| Field | Rules |
| --- | --- |
| Whole file | At most 64 KiB. Unknown keys are errors, so that typos don't go unnoticed |
| `plugin.id` | Lowercase reverse-DNS, equal to the directory name |
| `plugin.name`, `description` | At most 64 and 256 characters, without control or text direction characters |
| `plugin.version` | Semantic version |
| `executable` | Relative, without `..`; must resolve, symlinks included, to a file inside the directory. OS and architecture names are Rust's (`linux`, `macos`, `windows`; `x86_64`, `aarch64`) |
| `handlers.match` | A WebExtension match pattern limited to `https`, a lowercase domain optionally prefixed with `*.`, and no port. At most 32. Public suffixes such as `*.co.uk` are rejected |
| `behavior.display` | `window`: the plugin opens its own windows. `tab`: it draws into the tab, as [protocol.md](protocol.md) describes, and each tab gets an instance. Linux only so far |
| `permissions` | `audio`, `camera`, `clipboard`, `filesystem`, `microphone`, `network`, `notifications`. Only `network` and `clipboard` can be granted so far: a plugin that requires another isn't loaded, and an optional one is ignored. Without `network` there is no network access. `clipboard` is only informative. See [security.md](security.md) |

A plugin that breaks a rule isn't loaded, and `about:hyperfox` shows why.

Update sources and background execution are left out until something implements them;
`manifest_version` allows adding them.
