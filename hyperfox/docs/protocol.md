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
| → plugin | `{"type":"initialize","protocolVersion":1,"pluginId":…,"instanceId":1,"dataDir":…,"url":…}` | Always first. `dataDir` exists and is the plugin's own; on Linux it's the only place a plugin can write to |
| → plugin | `{"type":"openUrl","url":…}` | Show another address. Bring the window forward |
| → plugin | `{"type":"view","event":{…}}` | Only in a tab; see below |
| → plugin | `{"type":"shutdown"}` | Save and exit within 2 s. End of input means the same |
| → host | `{"type":"ready"}` | The interface is up. Required within 10 s |
| → host | `{"type":"openInBrowser","url":…}` | Show an http(s) address as a web page |

A minimal plugin in Python is `integration/test/browser/plugin.py`. For Rust, use
`hyperfox-plugin-sdk`.

### Plugins shown in a tab

With `display = "tab"` in the manifest. Linux only so far.

The plugin inherits shared memory as file descriptor 3. It has two slots, 67,108,864
bytes apart (4096 × 4096 × 4). To show a picture, write it to the start of a slot, as
rows of RGBA pixels without padding, for example with `pwrite`. Then send:

`{"type":"frame","slot":0,"width":1400,"height":760}`

Wait for `frameShown` before sending the next, and use the slots in turn. Positions and
sizes are in physical pixels.

| Event | Fields |
| --- | --- |
| `resize` | `width`, `height`, `scale`. Always the first, and again whenever it changes. Answer with a frame |
| `frameShown` | |
| `focus` | `focused` |
| `pointerMove` | `x`, `y` |
| `pointerLeave` | |
| `pointerButton` | `x`, `y`, `button` (`primary`, `middle`, `secondary`), `pressed` |
| `wheel` | `x`, `y`, `deltaX`, `deltaY` |
| `key` | `key` as in the DOM's `KeyboardEvent.key`, `pressed`, `repeat`, `ctrl`, `shift`, `alt`, `meta` |
| `text` | `text` to insert. Don't insert text because of `key` events |

`{"type":"cursor","name":"pointer"}` changes the mouse pointer to a CSS cursor.

Minimal examples are `integration/test/browser/tab_plugin.py` and, with the Rust SDK,
`plugins/demo`.

## Browser ↔ host

| Direction | Message |
| --- | --- |
| → host | `{"type":"hello","protocolVersion":1}` |
| → browser | `{"type":"hello","protocolVersion":1,"hostVersion":…,"plugins":[{"id","name","version","description","matches","permissions","display","sandbox"}],"rejected":[{"directory","reason"}]}` |
| → host | `{"type":"activate","requestId":1,"pluginId":…,"url":…}` |
| → browser | `{"type":"activated","requestId":1,"instanceId":1,"frames":…}`, where `frames` is the path of the shared memory of a plugin in a tab |
| → host | `{"type":"view","instanceId":1,"event":{…}}` |
| → browser | `{"type":"frame","instanceId":1,"slot":0,"width":…,"height":…}` |
| → browser | `{"type":"cursor","instanceId":1,"name":…}` |
| → host | `{"type":"closeInstance","instanceId":1}` |
| → browser | `{"type":"activateFailed","requestId":1,"message":…}` |
| → host | `{"type":"close","pluginId":…}` |
| → browser | `{"type":"openInBrowser","pluginId":…,"instanceId":1,"url":…}` |
| → browser | `{"type":"pluginExited","pluginId":…,"instanceId":1,"clean":true}` |

## Versioning

The number changes when a message changes incompatibly. The browser and the host
ship together and must agree exactly. Plugins declare the range they support in
their manifest.
