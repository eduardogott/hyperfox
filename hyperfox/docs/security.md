# Security

## State of the prototype

How well plugins are isolated depends on the system. The approval page says which
case applies, and asks again if a plugin is later isolated less than when it was
approved, or wants more permissions.

| Level | When | Plugins can |
| --- | --- | --- |
| Full | Linux with Landlock (5.13 or newer), and Windows | Do only what [Sandbox on Linux](#sandbox-on-linux) and [Sandbox on Windows](#sandbox-on-windows) list |
| None | Other systems, Linux without Landlock, and Wine | Do anything the user's account can. **Only install plugins whose code you trust** |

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
| Browser secrets in the environment or open files | Only an allowlist of variables reaches plugins; inherited descriptors and handles are limited to three pipes and the shared memory |

What doesn't:

- A plugin approved for a site receives any address on it, and a link on a web page
  can choose that address. Plugins must treat addresses as untrusted input.
- An unapproved plugin isn't started, but any other program running as the user can
  change the approvals in the profile, or the browser itself.
- A plugin can draw anything in its tab, including imitations of websites or
  of the browser. The bar above it, with its name, is the browser's.
- A plugin can replace what is in the clipboard shortly after the user pressed a key or
  clicked in it, not only when asked to copy. It can't read the clipboard.
- Plugin packages aren't signed.
- The HTTP client stores the requests a user saves unencrypted, including credentials
  in them, in a file only that user can read. It should use the OS keychain.
- Packages have no automatic updates, so security fixes need a new build.

`about:hyperfox` runs in the parent process with system privileges, like
`about:preferences`. It only writes plugin-supplied text through Fluent and
`textContent`, under a CSP that allows only `chrome:` resources.

## Sandbox on Linux

`native-host/src/sandbox/linux.rs`. The host starts itself again; that process restricts
itself with Landlock and seccomp and then turns into the plugin, so the restrictions
are in place before any of the plugin's code runs. They also apply to everything the
plugin starts, and can't be lifted. Neither needs privileges or other programs.
Bubblewrap would, and Ubuntu restricts the user namespaces it depends on.

| Resource | Access |
| --- | --- |
| Its own data directory | Read and write. `HOME` and `TMPDIR` point there |
| Its own installation, system programs and libraries | Read and execute |
| Fonts, time zone and certificate configuration | Read |
| Hardware information in `/sys` and `/proc`, its own process | Read |
| GPU, display server | None |
| Everything else in the file system, including `/tmp` and the user's files | None |
| Network | With the `network` permission: IPv4 and IPv6, any address, including the local network and this computer |
| D-Bus, systemd, sockets of other programs | None: Unix sockets can't be created |
| Other processes | No tracing, reading memory or environment, or shared memory. No signals on Linux 6.12 or newer |

`native-host/tests/probe.py` tries to get around this in 18 ways. The tests check that
all of them work outside the sandbox and none do inside.

Known gaps:

- **Names of files.** Landlock doesn't hide whether a path exists, its size or its
  dates from a plugin that guesses the path.
- **Resources.** A plugin can use up memory, CPU and disk space.
- **Network** is all or nothing. It isn't limited to the plugin's sites.
- **The kernel** remains exposed: system calls are allowed unless listed, because each
  language's runtime needs different ones.
- **Lookups through real DNS servers** haven't been tested.
- **Screen readers can't read plugins**, and desktop notifications and file dialogs don't
  work. Those need the host as a go-between.
- Programs from the user's home directory, such as a Python from `pyenv`, can't run.

## Sandbox on Windows

`native-host/src/sandbox/windows.rs`. Each plugin runs in an AppContainer named
`hyperfox.` plus its identifier, which is what Windows uses for apps from its store. It
owns nothing by default. A job object ends the plugin together with the host.

| Resource | Access |
| --- | --- |
| Its own data directory | Read and write. The host adds the container to the directory's access list |
| Its own installation | Read and execute, added the same way |
| Windows's own files, and what the administrator opened to all app packages | Read |
| The user's files | None |
| Network | With the `network` permission: the internet and the local network, but not this computer |
| Other processes, clipboard, global hooks, other programs' windows | None |

`native-host/tests/windows.rs` attempts the forbidden things with a plugin made for that.

Known gaps:

- **Servers on this computer.** Windows blocks them for all containers, which limits the
  HTTP client. Its error message explains the exemption an administrator can add:
  `CheckNetIsolation LoopbackExempt -a -n=hyperfox.org.hyperfox.http-client`.
- **Profiles share containers.** The same plugin in two browser profiles is one identity
  to Windows, so one instance can read the other's data.
- **Traces.** Windows keeps a small registration per plugin after Hyperfox is deleted.
- **Identifiers** longer than 55 characters are too long for a container's name, and
  such a plugin doesn't start.
- Resources, the kernel and the network as a whole are as on Linux.

## Still to do

- macOS: the App Sandbox entitlement. `sandbox-exec` is deprecated.
- Requests the host brokers for files, notifications, microphone and camera. Until
  then, plugins that require one of them aren't loaded.
- Storing credentials in the OS keychain, limits on resources, and accessibility.

Firefox's own sandbox code assumes a child that runs Firefox's binaries and sandboxes
itself early (`process_bin_type` is `Self` or `PluginContainer`), so it can't be
pointed at an arbitrary executable. None of Firefox's own protections were changed.
