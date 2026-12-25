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
hyperfox/scripts/install-native.sh
```

Run it again after changing Rust code under `hyperfox/`. Changes to
`hyperfox/integration/` need `./mach build faster`.

## Running

```bash
./mach run
```

Open `https://example.org/`. The first visit asks for permission; `about:hyperfox`
lists the plugins. On Linux the demo plugin also needs `libxkbcommon-x11-0`, which it
loads at run time.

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
