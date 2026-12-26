#!/bin/sh
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at http://mozilla.org/MPL/2.0/.

# Builds the native host and the first-party plugins and copies them next to a
# built browser, for Windows if the browser is for that. Usage: hyperfox/scripts/install-native.sh [--with-demo] [OBJDIR]

set -eu

plugins="http-client"
if [ "${1:-}" = "--with-demo" ]; then
  plugins="$plugins demo"
  shift
fi

root=$(cd "$(dirname "$0")/../.." && pwd)
bin="${1:-$root/obj-hyperfox}/dist/bin"
if [ ! -d "$bin" ]; then
  echo "error: $bin does not exist; build the browser first" >&2
  exit 1
fi
bin=$(cd "$bin" && pwd)

cd "$root/hyperfox"
target_dir="${CARGO_TARGET_DIR:-$root/obj-hyperfox-native}"
if [ -e "$bin/hyperfox.exe" ]; then
  platform=windows-x86_64
  suffix=.exe
  sdk=$(cd "${WINSYSROOT:-$root/../hyperfox-windows-sdk}" && pwd)
  llvm=/usr/lib/llvm-20/bin
  export CARGO_BUILD_TARGET=x86_64-pc-windows-msvc
  export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER="$llvm/lld-link"
  # Windows has no C library of its own that the plugins could rely on.
  export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-Clink-arg=/winsysroot:$sdk -Clink-arg=/vfsoverlay:$sdk/overlay.yaml -Ctarget-feature=+crt-static"
  export CC_x86_64_pc_windows_msvc="$llvm/clang-cl"
  export AR_x86_64_pc_windows_msvc="$llvm/llvm-lib"
  export CFLAGS_x86_64_pc_windows_msvc="/winsysroot $sdk -Xclang -ivfsoverlay -Xclang $sdk/overlay.yaml"
  target="$target_dir/$CARGO_BUILD_TARGET/release"
else
  platform=linux-x86_64
  suffix=
  target="$target_dir/release"
fi
cargo build --release --locked

install -m 755 "$target/hyperfox-host$suffix" "$bin/"
rm -rf "$bin/native-plugins"
for plugin in $plugins; do
  manifest="plugins/$plugin/package/plugin.toml"
  id=$(sed -n 's/^id = "\(.*\)"$/\1/p' "$manifest")
  executable=$(sed -n "s/^$platform = \"\(.*\)\"$/\1/p" "$manifest")
  mkdir -p "$bin/native-plugins/$id"
  install -m 755 "$target/$executable" "$bin/native-plugins/$id/"
  install -m 644 "$manifest" "$bin/native-plugins/$id/"
  echo "Installed $id"
done
python3 scripts/third-party-licenses.py > "$bin/native-plugins/THIRD-PARTY-LICENSES.txt"
