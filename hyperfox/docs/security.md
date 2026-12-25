# Security

## State of the prototype

**Plugins are not sandboxed.** A plugin runs with all the rights of the user's
account, and the permissions in its manifest aren't enforced. The approval page
says so. Install only plugins whose code you trust.

What does hold:

| Threat | Mitigation |
| --- | --- |
| Plugin crash or hang | Separate process; the host reports crashes and enforces a startup timeout |
| Plugin memory corruption reaching the browser | No shared address space; messages are length-limited JSON |
| Malicious manifest | Strict parsing, path and symlink checks; see [plugin-manifest.md](plugin-manifest.md) |
| Plugin claiming unrelated sites | `https` only, no bare or public suffix wildcards, approval by the user |
| Update silently widening its sites | Approval covers exact patterns; new ones ask again |
| Website starting a plugin by itself | Needs approval and a user gesture |
| Website opening or framing `about:hyperfox` | The page isn't linkable from content |
| Interception of sign-in flows | Redirects, form posts and popups with an opener stay on the web |
| Plugin opening privileged addresses | Host and browser both accept only http(s), and load it with a null principal |
| Other local processes joining the connection | Inherited pipes only, no listening endpoint |
| Browser secrets in the environment | Only an allowlist of variables reaches plugins |

What doesn't:

- A plugin approved for a site receives any address on it, and a link on a web page
  can choose that address. Plugins must treat addresses as untrusted input.
- An unapproved plugin isn't started, but any program running as the user can
  change the approvals in the profile, or the browser itself.
- A plugin can bring the browser to the front by calling `openInBrowser`.
- Plugin packages aren't signed.
- The HTTP client stores the requests a user saves unencrypted, including credentials
  in them, in a file only that user can read. It should use the OS keychain.
- Packages have no automatic updates, so security fixes need a new build.

`about:hyperfox` runs in the parent process with system privileges, like
`about:preferences`. It only writes plugin-supplied text through Fluent and
`textContent`, under a CSP that allows only `chrome:` resources.

## Sandboxing plan (proposed)

Firefox's sandbox code assumes a child that runs Firefox's binaries and sandboxes
itself early (`process_bin_type` is `Self` or `PluginContainer`). It can't simply be
pointed at an arbitrary executable, so the host should apply the platform's
mechanism when launching:

- Linux: Landlock and seccomp-bpf, or bubblewrap, with portals for files and
  notifications.
- Windows: AppContainer or a restricted token, plus a job object.
- macOS: the App Sandbox entitlement. `sandbox-exec` is deprecated.

Permissions then map to sandbox rules or to requests the host brokers. Credentials
should go through the OS keychain. Resource limits belong in the same step.

None of Firefox's own protections were changed.
