#!/bin/sh
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at http://mozilla.org/MPL/2.0/.

# Builds an optimised Hyperfox and packages it as a tarball for Linux x86_64.

set -eu

cd "$(dirname "$0")/../.."
export MOZCONFIG="$PWD/hyperfox/config/mozconfig.linux-release"
objdir="$PWD/obj-hyperfox-release"

./mach build
hyperfox/scripts/install-native.sh "$objdir"
./mach package
ls -lh "$objdir"/dist/hyperfox-*.tar.xz
