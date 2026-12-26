# Architecture

Labels: **[V]** verified in this source tree (Firefox 164.0a1) or by running it,
**[P]** proposed design, **[U]** assumption nobody has tested yet. Sections 1–5
describe code that exists unless they say otherwise.

Related documents: [plugin manifest](plugin-manifest.md), [protocol](protocol.md),
[security](security.md), [privacy and telemetry](privacy-telemetry.md),
[upstream, licensing and trademarks](upstream.md), [building](building.md).

## 1. Overview

```mermaid
flowchart LR
  subgraph FP["Firefox parent process"]
    HTTP["Necko<br/>http-on-modify-request"] --> R["NativePlugins.sys.mjs<br/>router"]
    R --> A["about:hyperfox<br/>page in the tab"]
    R <--> C["NativeHost.sys.mjs"]
  end
  C <-->|"stdin / stdout<br/>framed JSON"| H["hyperfox-host<br/>(Rust)"]
  H <-->|"stdin / stdout<br/>framed JSON"| P1["Plugin process"]
  H <--> P2["Plugin process"]
  P1 -->|"pictures in<br/>shared memory"| A
```

There are three kinds of process and two pipes. Firefox never loads plugin code,
and plugins never talk to Firefox directly, so a plugin crash can't take the
browser down. Nothing listens on a socket, so other local processes have nothing
to connect to.

A routed navigation:

```mermaid
sequenceDiagram
  actor U as User
  participant N as Necko
  participant R as Router
  participant T as about:hyperfox
  participant H as Host
  participant P as Plugin
  U->>N: open https://example.org/x
  N->>R: http-on-modify-request
  R->>N: cancel
  R->>T: load in the same tab
  opt first use
    T->>U: allow this plugin?
  end
  T->>H: activate(plugin, url)
  H->>P: spawn + initialize
  P->>H: ready
  H->>T: activated
  Note over T: "Open original website" stays available
  alt plugin fails to start
    H->>T: activateFailed
    T->>N: load the website
  end
```

## 2. Relevant Firefox subsystems

All **[V]**.

| Subsystem | Where | Relevance |
| --- | --- | --- |
| Document loads | `netwerk/ipc/DocumentLoadListener.cpp` | Top-level loads run in the parent process, so the parent sees every navigation without help from content processes |
| Request observers | `netwerk/protocol/http/nsHttpChannel.cpp`, `nsIHttpProtocolHandler.idl` | `http-on-modify-request` fires in `ContinuePrepareToConnect`, before the cache, the connection and the service worker check in `Connect` |
| Precedents | `ASWebAuthSessionService.sys.mjs`, enterprise policies' `WebsiteFilter.sys.mjs`, `WebRequest.sys.mjs` | Existing chrome code inspects and cancels top-level loads through these observers |
| Child processes | `toolkit/modules/subprocess/` | Launches executables with piped stdio from parent-process JS on every desktop platform. Native messaging is built on it |
| Startup hooks | Category manager, `BrowserUtils.callModulesFromCategory` | Any manifest can register for `browser-idle-startup` and similar, so no upstream JS has to call us |
| `about:` pages | `nsIAboutModule`, `components.conf` | Can be implemented in JS from any directory. `AboutRedirector.cpp` needs no change |
| URL patterns | `MatchPattern.webidl` | The matcher WebExtensions use. It ignores ports, which the router checks itself |
| Public suffixes | `Services.eTLD` | Rejects patterns such as `*.co.uk` |
| Default prefs | `modules/libpref/Preferences.cpp` | Files load in *reverse* alphabetical order, hence the name `00-hyperfox.js` |
| Sandboxing | `security/sandbox/`, `ipc/glue/Utility*`, `geckoprocesstypes` | Built around processes that run Firefox's own binaries; see section 6 |
| Build | `mach`, `moz.build`, `moz.configure` | One `DIRS` entry pulls in our directory |

## 3. URL routing

### Where to intercept

| Option | Verdict |
| --- | --- |
| **`http-on-modify-request` in the parent** | **Chosen.** No upstream change; sees typed addresses, links, session history and external links; runs before service workers answer |
| `nsIContentPolicy` | Runs in several processes and must decide synchronously; the principal and gesture information we need is easier to get from the channel |
| Overriding tab or URL bar load functions | Misses navigations started by content |
| Hook in `DocumentLoadListener::Open` | Cleanest in principle, and Android already has one there (`OnLoadRequest`), but it means patching Necko |
| WebExtension `webRequest` | Works, but is an extension with extra indirection |

HTTPS-First treats a cancelled upgrade as a failure and retries over plain HTTP, so
the router clears the upgrade marker on the request first **[V, tested]**.

Known gaps: a DNS lookup or speculative connection to the site can still happen
before the observer runs **[V, source]**. A navigation served from a speculation
rules prefetch may not open a new channel, in which case the website loads **[U]**.

### When a navigation is routed

All of these must hold; otherwise Firefox carries on normally.

- The plugin is installed, compatible and enabled.
- The scheme is `https`, the port is the default, there are no credentials in the
  URL, and one of the plugin's patterns matches.
- It is a top-level `GET` document load in a normal tab. The check uses the
  content policy type because `isDocument` is also true for prefetches **[V]**.
- No HTTP redirect led there and the tab has no `window.opener`. This keeps OAuth
  and other sign-in flows on the web.
- The tab isn't private or in a container: a plugin can't keep those identities apart.
- The user hasn't chosen the website for this plugin in this tab.

The plugin starts on its own only if the user approved it for its current
patterns *and* caused the navigation (typed, clicked, or opened from another
application). Otherwise the page waits for a click.

### Getting back to the website

"Open original website" loads the address with the original triggering principal,
so a cross-site link keeps cross-site semantics (`SameSite` cookies, for example).
After a session restore that principal is gone and a null principal is used.
The choice holds for that plugin in that tab until the tab closes.
`about:hyperfox` without parameters disables plugins permanently.

If two plugins match, the first by identifier wins. That is a placeholder.

## 4. Native host

`hyperfox-host` is started once, when the browser becomes idle after startup, and
exits when the browser closes its stdin. It

- scans the plugin directories and validates each manifest;
- starts a process per tab on demand, isolated and with a filtered environment;
- fails an activation when the plugin exits or doesn't report `ready` in 10 s;
- treats a malformed message as fatal for that plugin only;
- asks plugins to stop at shutdown and kills them after 2 s.

It uses threads and blocking I/O, with no async runtime: it handles a few
messages per user action. The browser restarts it up to three times if it dies.

### Why this IPC

| Option | Assessment |
| --- | --- |
| **stdio, 4-byte length + JSON** | **Chosen.** `Subprocess` supports it today, any language can implement it, and access is limited to parent and child |
| Native messaging | The same framing, but tied to an extension identity and to manifests in per-user system directories. We reuse the idea and `Subprocess`, not the API |
| Local sockets or named pipes | Need authentication against other local processes; no benefit yet |
| Gecko IPDL / Mojo ports | Peers must be built with Gecko, which rules out independent plugins |
| Host as a library inside Firefox | Loses crash isolation and usefulness outside the browser |

JSON is fine for control messages. Pixels and audio must not go through it; see
section 6.

## 5. Repository layout

```
hyperfox/            everything project-owned
  Cargo.toml         separate Cargo workspace with its own lock file
  config/ docs/ integration/ native-host/ plugins/ scripts/ sdk/
browser/, toolkit/…  upstream, with the patches listed in upstream.md
```

The separate workspace is deliberate. Joining the root one would put us in
upstream's `Cargo.lock`, vendored crates and supply-chain audits, and make every
upstream merge conflict-prone. The price is that `mach` doesn't build the host;
`scripts/install-native.sh` does. Moving a plugin to its own repository only
requires publishing the SDK crate.

## 6. Showing a plugin inside a tab

Every plugin is shown in its tab; none opens windows. Firefox has nothing ready-made for
this: NPAPI and its windowed plugins are gone, and `WindowType` has no plugin kind any
more **[V]**.

| Option | For | Against |
| --- | --- | --- |
| **A. Shared surface**: the plugin renders off-screen; Firefox composites the buffer in the tab | Works the same on X11, Wayland, Windows and macOS; clipping, scrolling, tab switching and screenshots just work; fits sandboxing | Input, IME, cursor, accessibility and frame timing need a protocol. Needs a small native component |
| **B. Native child window** placed over the tab | Plugin keeps its normal toolkit; quick on X11 and Windows | Always on top of browser UI, focus problems, breaks when tabs move. A Wayland client can't embed another client's surface |
| **C. UI description** rendered by Firefox | Small, accessible, easy to sandbox | Not a native renderer; every plugin must use our widget set |
| **D. Separate windows** | Plugins keep their toolkit; what the first prototype did | Not in a tab, and X11 lets windows spy on each other |

We go for A, in steps:

1. **Done.** Shared memory frames drawn into a canvas in `about:hyperfox`, with mouse,
   keyboard, text and focus forwarded.
2. **[P]** GPU buffers. The compositor already accepts DMA-BUF, IOSurface and D3D11
   surfaces between its own processes (`SurfaceDescriptorDMABuf` and siblings in
   `LayersSurfaces.ipdlh`) **[V]**. Whether a buffer from a foreign process can be
   imported without touching Gecko beyond one new component is **[U]**. The
   measurements below suggest that only video, 3D and very large windows need it.
3. **[P]** Accessibility, drag and drop, and showing what an input method is composing.

### How it works

```
plugin ──pixels──▶ shared memory ──SharedFrames.sys.mjs──▶ canvas in about:hyperfox
   ▲                                                             │
   └────── host ◀──── resize, pointer, key, text, frameShown ────┘
```

- The host creates the memory and gives the plugin a descriptor or handle. On Linux it is
  a memfd with a sealed size, and the browser reads it through `/proc/HOST/fd/N`. On
  Windows it is a file mapping without a file, with a random name that the browser opens
  through ctypes. This needed no native component and no change to Gecko.
- There are two slots. The plugin fills one, announces it, and waits for `frameShown`,
  which `requestAnimationFrame` paces. So it can't flood the browser, and hardly draws
  while its tab is in the background.
- Text comes from an invisible text field, so dead keys and input methods work.
  Browser shortcuts keep working too; the plugin sees them but can't block them.
- Each tab has a process of its own, which ends when the tab closes, reloads or goes
  elsewhere. Unsaved state is lost then. A plugin that needs shared state between tabs
  has to coordinate through its data directory.
- The browser handles the clipboard. It hands over what the user pastes, asks for the
  selection when the user copies or cuts, and writes that itself. A plugin can also copy
  by itself, for a "Copy" button, within 5 seconds of a key press or click in it.
- Plugins never connect to the display server or the graphics driver, which would
  weaken their isolation.
- `sdk/egui` runs interfaces written with [egui](https://github.com/emilk/egui) this
  way. Its rasterizer takes the place of OpenGL and a window library. It only draws when
  the interface changes.

Known limits: areas above 4096 × 4096 pixels are cut off, and screen readers see only
the plugin's name.

### Cost

Packaged build, 1400 × 760 pixels, demo plugin, no GPU:

| | |
| --- | --- |
| From the input event to the new picture on the canvas | 4.7 ms median, 9.9 ms for the slowest 5% |
| Frame rate while updating without pause | 59.5 per second |
| Frames during one second in a background tab | 2 |
| Plugin memory, plus shared memory | 4.8 MB + 8.5 MB |
| CPU while idle | None measurable |

Reading and drawing a 1920 × 1000 frame takes the browser 3.8 ms, most of it outside the
main thread. The time until the screen itself changes isn't included.

## 7. Roadmap

| Phase | Contents | Done when |
| --- | --- | --- |
| **0. Prototype** | This code | The checks in section 8 pass |
| **1. Daily use on Linux** | ~~Name, packaging of host and plugins~~ (done). Icon, release or ESR base, updates, installing a plugin from a file, routing before the host is ready, choosing between plugins | You can use it as your main browser |
| **2. First real plugin** | ~~HTTP client, with a memory benchmark against the website~~ (first version done). Environments, authentication helpers, import from Hoppscotch | Measurements justify the approach |
| **3. Sandboxing** | ~~Linux and Windows: files, network, processes~~ (done). macOS, brokered permissions | A plugin without a permission can't use the resource |
| **4. In-tab rendering** | ~~Section 6, step 1, for every plugin~~ (done). Step 2 if needed | The phase 2 plugin runs in a tab |
| **5. Other platforms** | ~~Windows package~~ (first version, see [building.md](building.md) for what was tested). Installer and signing for Windows, then macOS | Tests run on each |

Phase 2 comes before the sandbox and embedding so that a real plugin shapes
them. Where [security.md](security.md) says that plugins aren't fully isolated, only install those you trust.

## 8. The prototype

Smallest set of changes: three upstream files with small edits, one directory added.

| Requirement | Covered by |
| --- | --- |
| Firefox starts normally; other URLs unaffected | `browser_plugin_routing.js` |
| Rust host launches and communicates | `native-host/tests/host.rs`, `browser_plugin_routing.js` |
| Plugin discovered through a manifest and registers a URL | Same |
| Test URL (`https://example.org/*`) starts or activates it | Same |
| Plugin shows its interface in the tab | `browser_plugin_tab.js` |
| Real plugins work in it, including the clipboard | `browser_plugin_tab.js`, and `plugins/http-client` checked by hand |
| Isolation and shared memory on Windows | `native-host/tests/windows.rs` |
| Bypass to the original website | `browser_plugin_routing.js` |
| Failure falls back to the website | `browser_plugin_failure.js` |
| Telemetry and crash uploads off | `browser_privacy_defaults.js`, [privacy-telemetry.md](privacy-telemetry.md) |

## 9. Measurements

One machine (4 cores, Linux, virtual display), release build of the Rust code. The
demo plugin does almost nothing, so this shows the platform's overhead and says
nothing about replacing a real web application.

| | Proportional memory | Private dirty memory | Binary |
| --- | --- | --- | --- |
| Host, idle | 0.8 MB | 0.3 MB | 1.1 MB |
| Demo plugin, window open | 4.4 MB | 1.2 MB | 2.9 MB |

The first real comparison: how much the memory of the whole browser, plugins included,
grows when `https://hoppscotch.io/` opens. Packaged release build, proportional memory,
12 seconds after opening, one run each.

| | Before | After | Growth |
| --- | --- | --- | --- |
| Website in a tab | 483 MB | 744 MB | 260 MB |
| HTTP client plugin | 483 MB | 571 MB | 88 MB |

Read it with these limits in mind:

- the plugin does much less than the website;
- the website was Hoppscotch's official self-hosted build served locally, without its
  backend, because the test machine couldn't reach the public site;
- the machine has no GPU. Mesa's software renderer accounts for about half of the
  plugin's memory, and the website is also affected. Repeat it on real hardware;
- CPU, battery and memory after long use weren't compared.

## 10. Limitations and open questions

- **Startup window.** Addresses opened before the host has answered go to the
  website. Caching the plugin list in the profile would fix it.
- **Address bar.** It shows `about:hyperfox?…` instead of the original address.
- **Unsaved state** in a plugin is lost when its tab closes or reloads.
- **History.** Routed visits aren't recorded.
- **Identity.** Should plugins ever serve containers or private windows?
- **Site data.** Can a plugin use the user's web session for its site? Handing out
  cookies would undermine the permission model; signing in separately is safer.
- **Which services** offer an API and terms that allow a third-party native client?
  WhatsApp has no public client API; Spotify's requires Premium and restricts
  playback clients. Check current terms before starting on either **[U]**.
- **Idle cost.** Should the host exit when nothing is running?
- **Release channel.** ESR or regular releases? See [upstream.md](upstream.md).
