#!/bin/sh
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at http://mozilla.org/MPL/2.0/.

# Builds the native host and the first-party plugins and copies them next to a
# built browser. Usage: hyperfox/scripts/install-native.sh [OBJDIR]

set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
bin="${1:-$root/obj-hyperfox}/dist/bin"
if [ ! -d "$bin" ]; then
  echo "error: $bin does not exist; build the browser first" >&2
  exit 1
fi

cd "$root/hyperfox"
cargo build --release --locked

target="${CARGO_TARGET_DIR:-$root/obj-hyperfox-native}/release"
install -m 755 "$target/hyperfox-host" "$bin/"

demo="$bin/native-plugins/org.hyperfox.demo"
mkdir -p "$demo"
install -m 755 "$target/hyperfox-demo-plugin" "$demo/"
install -m 644 plugins/demo/package/plugin.toml "$demo/"

echo "Installed the native host and org.hyperfox.demo into $bin"
