# Building

Tested on Ubuntu 24.04, x86_64. Windows and macOS haven't been tried.

## With Mozilla's toolchain

`./mach bootstrap` installs it. Then point a mozconfig at the shared options:

```
. "$topsrcdir/hyperfox/config/mozconfig.common"
```

## With distribution packages

For machines that can't reach Mozilla's servers:

```bash
sudo apt-get install clang-20 lld-20 llvm-20 libclang-20-dev ccache nasm m4 zip unzip \
  libgtk-3-dev libdbus-1-dev libasound2-dev libpulse-dev libx11-xcb-dev libxt-dev \
  libxtst-dev libxrandr-dev libcurl4-openssl-dev
```

```bash
cargo install cbindgen --version '^0.29.4' --locked
```

```bash
export MOZCONFIG=$PWD/hyperfox/config/mozconfig.linux-dev
```

```bash
./mach build
```

This configuration builds without RLBox and with little optimisation. It is for
development only.

## Host and plugins

```bash
hyperfox/scripts/install-native.sh --with-demo
```

Without `--with-demo` it leaves out the demo plugin, which isn't meant for users.

Run it again after changing Rust code under `hyperfox/`. Changes to
`hyperfox/integration/` need `./mach build faster`.

## Running

```bash
./mach run
```

Open `https://example.org/`. The first visit asks for permission; `about:hyperfox`
lists the plugins. `https://hoppscotch.io/` opens the HTTP client in a window, and
`https://example.org/` the demo in the tab. In X11 sessions the HTTP client also needs
`libxkbcommon-x11-0`, which it loads at run time.

## Packaging for Linux

`mozconfig.linux-release` builds with optimisation and with the RLBox sandbox around
third-party parsers, which needs a WebAssembly toolchain:

```bash
sudo apt-get install wasi-libc libclang-rt-20-dev-wasm32 libc++-20-dev-wasm32 \
  libc++abi-20-dev-wasm32
```

```bash
hyperfox/scripts/package-linux.sh
```

The result is `obj-hyperfox-release/dist/hyperfox-VERSION.en-US.linux-x86_64.tar.xz`.
It runs on distributions with the glibc of the build machine or a newer one: 2.39 for
Ubuntu 24.04. To install it for the current user, with a menu entry:

```bash
hyperfox/scripts/install-linux.sh hyperfox-VERSION.en-US.linux-x86_64.tar.xz
```

It goes to `~/.local/opt/hyperfox`, and the profile to `~/.hyperfox`, apart from
Firefox's. To uninstall, delete both and
`~/.local/share/applications/hyperfox.desktop`. There are no automatic updates, so
rebuild when Firefox publishes security fixes.

The build uses neither profile-guided nor link-time optimisation, both of which
Mozilla's have. Expect it to be slower than Firefox.

## Tests

```bash
(cd hyperfox && cargo test)
```

```bash
./mach mochitest --headless hyperfox/integration/test/browser/
```

The browser tests need the host from `install-native.sh`, and Python 3. The host
doesn't start by itself in browser tests, because many of upstream's use
`example.org`.
