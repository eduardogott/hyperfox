# Protocol, version 1

Used on two connections: browser ↔ host and host ↔ plugin. Both run over the
child process's stdin and stdout.

Each message is a 32-bit little-endian byte length followed by that many bytes of
UTF-8 JSON, at most 1 MiB. Every message is an object with a `type`. Unknown or
malformed messages end the connection. A plugin must not write anything else to
stdout; stderr is free for logging.

## Host ↔ plugin

| Direction | Message | Meaning |
| --- | --- | --- |
| → plugin | `{"type":"initialize","protocolVersion":1,"pluginId":…,"instanceId":1,"dataDir":…,"url":…,"frames":3}` | Always first. `dataDir` exists and is the only place an isolated plugin can write to. `frames` is described below |
| → plugin | `{"type":"view","event":{…}}` | Something happened in the tab; see below |
| → plugin | `{"type":"shutdown"}` | Save and exit within 2 s. End of input means the same |
| → host | `{"type":"ready"}` | The interface is up. Required within 10 s |
| → host | `{"type":"openInBrowser","url":…}` | Show an http(s) address as a web page |

### Drawing

Each tab has an instance of its own, which draws into shared memory. `frames` is a file
descriptor on Linux, always 3, and the handle of a file mapping on Windows. The memory
has two slots, 67,108,864 bytes apart (4096 × 4096 × 4). To show a picture, write it to
the start of a slot, as rows of RGBA pixels without padding. Then send:

`{"type":"frame","slot":0,"width":1400,"height":760}`

Wait for `frameShown` before sending the next, and use the slots in turn. Positions and
sizes are in physical pixels.

On Linux, `pwrite` works. On Windows, map the memory with `MapViewOfFile` and commit the
part you are going to use with `VirtualAlloc(…, MEM_COMMIT, PAGE_READWRITE)` before
writing to it. Until then it takes up no memory, and touching it crashes the plugin. The
Rust SDK's `Surface` does all this.

| Event | Fields |
| --- | --- |
| `theme` | `dark`. Always the first, and again whenever it changes |
| `resize` | `width`, `height`, `scale`. Follows `theme`, and comes again whenever it changes. Answer with a frame |
| `frameShown` | |
| `focus` | `focused` |
| `pointerMove` | `x`, `y` |
| `pointerLeave` | |
| `pointerButton` | `x`, `y`, `button` (`primary`, `middle`, `secondary`), `pressed` |
| `wheel` | `x`, `y`, `deltaX`, `deltaY` |
| `key` | `key` as in the DOM's `KeyboardEvent.key`, `pressed`, `repeat`, `ctrl`, `shift`, `alt`, `meta` |
| `text` | `text` to insert. Don't insert text because of `key` events |
| `paste` | `text` to insert. Long text arrives as several events |
| `copy`, `cut` | The user wants the selection. Answer with a `copy` message |

`{"type":"copy","text":…,"done":true}` puts text into the clipboard. Send text that
doesn't fit into a message in pieces, with `done` false except in the last. The browser
ignores it if the user hasn't pressed a key or clicked in the plugin for 5 seconds.

`{"type":"cursor","name":"pointer"}` changes the mouse pointer to a CSS cursor.

A minimal plugin in Python is `integration/test/browser/plugin.py`. In Rust,
`plugins/demo` uses only the SDK, and `plugins/http-client` egui through `sdk/egui`.

## Browser ↔ host

| Direction | Message |
| --- | --- |
| → host | `{"type":"hello","protocolVersion":1}` |
| → browser | `{"type":"hello","protocolVersion":1,"hostVersion":…,"plugins":[{"id","name","version","description","matches","permissions","sandbox"}],"rejected":[{"directory","reason"}]}` |
| → host | `{"type":"activate","requestId":1,"pluginId":…,"url":…}` |
| → browser | `{"type":"activated","requestId":1,"instanceId":1,"frames":…}`, where `frames` is the path of the shared memory on Linux and its name on Windows |
| → host | `{"type":"view","instanceId":1,"event":{…}}` |
| → browser | `{"type":"frame","instanceId":1,"slot":0,"width":…,"height":…}` |
| → browser | `{"type":"cursor","instanceId":1,"name":…}` |
| → browser | `{"type":"copy","instanceId":1,"text":…,"done":true}` |
| → host | `{"type":"closeInstance","instanceId":1}` |
| → browser | `{"type":"activateFailed","requestId":1,"message":…}` |
| → host | `{"type":"close","pluginId":…}` |
| → browser | `{"type":"openInBrowser","pluginId":…,"instanceId":1,"url":…}` |
| → browser | `{"type":"pluginExited","pluginId":…,"instanceId":1,"clean":true}` |

## Versioning

The number changes when a message changes incompatibly. The browser and the host
ship together and must agree exactly. Plugins declare the range they support in
their manifest.
