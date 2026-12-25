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
| → plugin | `{"type":"shutdown"}` | Save and exit within 2 s. End of input means the same |
| → host | `{"type":"ready"}` | The interface is up. Required within 10 s |
| → host | `{"type":"openInBrowser","url":…}` | Show an http(s) address as a web page |

A minimal plugin in Python is `integration/test/browser/plugin.py`. For Rust, use
`hyperfox-plugin-sdk`.

## Browser ↔ host

| Direction | Message |
| --- | --- |
| → host | `{"type":"hello","protocolVersion":1}` |
| → browser | `{"type":"hello","protocolVersion":1,"hostVersion":…,"sandbox":"none"\|"partial"\|"full","plugins":[{"id","name","version","description","matches","permissions"}],"rejected":[{"directory","reason"}]}` |
| → host | `{"type":"activate","requestId":1,"pluginId":…,"url":…}` |
| → browser | `{"type":"activated","requestId":1,"instanceId":1}` |
| → browser | `{"type":"activateFailed","requestId":1,"message":…}` |
| → host | `{"type":"close","pluginId":…}` |
| → browser | `{"type":"openInBrowser","pluginId":…,"url":…}` |
| → browser | `{"type":"pluginExited","pluginId":…,"instanceId":1,"clean":true}` |

## Versioning

The number changes when a message changes incompatibly. The browser and the host
ship together and must agree exactly. Plugins declare the range they support in
their manifest.
