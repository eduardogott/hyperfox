# Hyperfox

A Firefox fork that can replace selected web applications with native ones.
Everything specific to the fork lives in this directory; the rest of the tree is
upstream Firefox plus the small patches listed in [docs/upstream.md](docs/upstream.md).

| Path | Contents |
| --- | --- |
| `branding/` | Name and artwork; the icon is still a placeholder |
| `config/` | Build configurations |
| `docs/` | Documentation: start with [architecture.md](docs/architecture.md) |
| `integration/` | The browser side: router, host connection, `about:hyperfox`, default preferences |
| `native-host/` | Rust process that discovers, launches and supervises plugins |
| `plugins/` | First-party plugins |
| `scripts/` | Development, packaging and installation scripts |
| `sdk/egui/` | Shows interfaces written with egui in a tab |
| `sdk/rust/` | Wire protocol types and helpers for plugins written in Rust |

To build and run it, see [docs/building.md](docs/building.md).
