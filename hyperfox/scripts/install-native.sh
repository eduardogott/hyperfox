#!/bin/sh
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at http://mozilla.org/MPL/2.0/.

# Builds the native host and the first-party plugins and copies them next to a
# built browser. Usage: hyperfox/scripts/install-native.sh [--with-demo] [OBJDIR]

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
cargo build --release --locked

target="${CARGO_TARGET_DIR:-$root/obj-hyperfox-native}/release"
install -m 755 "$target/hyperfox-host" "$bin/"
for plugin in $plugins; do
  manifest="plugins/$plugin/package/plugin.toml"
  id=$(sed -n 's/^id = "\(.*\)"$/\1/p' "$manifest")
  executable=$(sed -n 's/^linux-x86_64 = "\(.*\)"$/\1/p' "$manifest")
  mkdir -p "$bin/native-plugins/$id"
  install -m 755 "$target/$executable" "$bin/native-plugins/$id/"
  install -m 644 "$manifest" "$bin/native-plugins/$id/"
  echo "Installed $id"
done
python3 scripts/third-party-licenses.py > "$bin/native-plugins/THIRD-PARTY-LICENSES.txt"
