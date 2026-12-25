# Security

## State of the prototype

How well plugins are isolated depends on the system. The approval page says which
case applies, and asks again if a plugin is later isolated less than when it was
approved, or wants more permissions.

| Level | When | Plugins can |
| --- | --- | --- |
| Full | Linux with Landlock (5.13 or newer): plugins shown in a tab, and all plugins in a Wayland session | Do only what [Sandbox on Linux](#sandbox-on-linux) lists |
| Partial | Plugins with their own windows in an X11 session | Also read the keyboard and control other windows, which X11 allows any program to do. That is enough to escape |
| None | Other systems, and Linux without Landlock | Do anything the user's account can. **Only install plugins whose code you trust** |

What does hold:

| Threat | Mitigation |
| --- | --- |
| Plugin crash or hang | Separate process; the host reports crashes and enforces a startup timeout |
| Plugin memory corruption reaching the browser | No shared address space; messages are length-limited JSON |
| Malicious manifest | Strict parsing, path and symlink checks; see [plugin-manifest.md](plugin-manifest.md) |
| Plugin claiming unrelated sites | `https` only, no bare or public suffix wildcards, approval by the user |
| Update silently widening its sites or permissions | Approval covers exact ones; new ones ask again |
| Website starting a plugin by itself | Needs approval and a user gesture |
| Website opening or framing `about:hyperfox` | The page isn't linkable from content |
| Interception of sign-in flows | Redirects, form posts and popups with an opener stay on the web |
| Plugin opening privileged addresses | Host and browser both accept only http(s), and load it with a null principal |
| Other local processes joining the connection | Inherited pipes only, no listening endpoint |
| Browser secrets in the environment or open files | Only an allowlist of variables reaches plugins; under Linux, inherited descriptors are closed |

What doesn't:

- A plugin approved for a site receives any address on it, and a link on a web page
  can choose that address. Plugins must treat addresses as untrusted input.
- An unapproved plugin isn't started, but any other program running as the user can
  change the approvals in the profile, or the browser itself.
- A plugin shown in a tab can draw anything there, including imitations of websites or
  of the browser. The bar above it, with its name, is the browser's.
- A plugin can bring the browser to the front by calling `openInBrowser`.
- Plugin packages aren't signed.
- The HTTP client stores the requests a user saves unencrypted, including credentials
  in them, in a file only that user can read. It should use the OS keychain.
- Packages have no automatic updates, so security fixes need a new build.

`about:hyperfox` runs in the parent process with system privileges, like
`about:preferences`. It only writes plugin-supplied text through Fluent and
`textContent`, under a CSP that allows only `chrome:` resources.

## Sandbox on Linux

`native-host/src/sandbox.rs`. The host starts itself again; that process restricts
itself with Landlock and seccomp and then turns into the plugin, so the restrictions
are in place before any of the plugin's code runs. They also apply to everything the
plugin starts, and can't be lifted. Neither needs privileges or other programs.
Bubblewrap would, and Ubuntu restricts the user namespaces it depends on.

| Resource | Access |
| --- | --- |
| Its own data directory | Read and write. `HOME` and `TMPDIR` point there |
| Its own installation, system programs and libraries | Read and execute |
| Fonts, graphics, time zone and certificate configuration | Read |
| Hardware information in `/sys` and `/proc`, its own process | Read |
| GPU | Render devices only |
| Everything else in the file system, including `/tmp` and the user's files | None |
| Network | With the `network` permission: IPv4 and IPv6, any address, including the local network and this computer |
| Other processes | No tracing, reading memory or environment, or shared memory. No signals on Linux 6.12 or newer |
| Display | None for plugins shown in a tab. Otherwise, under Wayland, the host opens the connection and hands it over |
| D-Bus, systemd, sockets of other programs | None: Unix sockets can't be created. In X11 sessions they can, because X11 needs them |

`native-host/tests/probe.py` tries to get around this in 18 ways. The tests check that
all of them work outside the sandbox and none do inside.

Known gaps:

- **Names of files.** Landlock doesn't hide whether a path exists, its size or its
  dates from a plugin that guesses the path.
- **Wayland compositors** decide what clients may do. Some, mostly those based on
  wlroots, let any client take screenshots or type into other windows.
- **The clipboard** can't be withheld from plugins with windows. Wayland gives it to the
  focused one. Plugins in a tab only get what the user pastes.
- **Resources.** A plugin can use up memory, CPU and disk space.
- **Network** is all or nothing. It isn't limited to the plugin's sites.
- **The kernel** remains exposed: system calls are allowed unless listed, because each
  toolkit and graphics driver needs different ones.
- **NVIDIA's driver, real GPUs, and lookups through real DNS servers** haven't been
  tested.
- Without D-Bus, **screen readers can't read plugins**, and desktop notifications and
  file dialogs through portals don't work. Those need the host as a go-between.
- Programs from the user's home directory, such as a Python from `pyenv`, can't run.

## Still to do

- Windows: AppContainer or a restricted token, plus a job object.
- macOS: the App Sandbox entitlement. `sandbox-exec` is deprecated.
- Requests the host brokers for files, notifications, microphone and camera. Until
  then, plugins that require one of them aren't loaded.
- Storing credentials in the OS keychain, limits on resources, and accessibility.

Firefox's own sandbox code assumes a child that runs Firefox's binaries and sandboxes
itself early (`process_bin_type` is `Self` or `PluginContainer`), so it can't be
pointed at an arbitrary executable. None of Firefox's own protections were changed.
