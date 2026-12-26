# Building

Tested on Ubuntu 24.04, x86_64, which also builds the Windows version. macOS hasn't been
tried.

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
lists the plugins. `https://hoppscotch.io/` opens the HTTP client, and
`https://example.org/` the demo.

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

## Packaging for Windows

On Linux, in addition to the packages above:

```bash
sudo apt-get install wine64 msitools cabextract make
```

```bash
rustup target add x86_64-pc-windows-msvc
```

Microsoft's compiler libraries and Windows SDK can't be part of this repository. This
script downloads them from Microsoft to `../hyperfox-windows-sdk`, 3.2 GB. By using
it you accept the license terms of Visual Studio's build tools:

```bash
hyperfox/scripts/fetch-windows-sdk.sh
```

```bash
hyperfox/scripts/package-windows.sh
```

The result is `obj-hyperfox-windows/dist/hyperfox-VERSION.en-US.win64.zip`. Extract it
anywhere and start `hyperfox.exe`. The profile goes to `%APPDATA%\hyperfox`. There is no
installer, and the programs aren't signed, so Windows warns before the first start.

What was tested, and where:

| | Windows Server (GitHub's runner) | Wine 9 |
| --- | --- | --- |
| Host, SDK and HTTP client: `cargo test` | Yes | Yes |
| Isolation and the network permission | Yes | Wine has no AppContainer, so plugins run without isolation there |
| The browser with the HTTP client in a tab: drawing, keyboard, mouse, clipboard, a request | **No** | Yes ¹ |
| Real graphics cards, high-resolution screens, input methods | **No** | No |

¹ With Firefox's own sandbox off and a stand-in for `userenv.dll`, because Wine 9 lacks
functions that Firefox calls.


WebGPU is off in this build, because Microsoft's shader compiler isn't included.

## Tests

```bash
(cd hyperfox && cargo test)
```

```bash
./mach mochitest --headless hyperfox/integration/test/browser/
```

`.github/workflows/hyperfox-windows.yml` runs the first on Windows after each push that
changes the Rust code.

The browser tests need the host from `install-native.sh`, and Python 3. The host
doesn't start by itself in browser tests, because many of upstream's use
`example.org`.
