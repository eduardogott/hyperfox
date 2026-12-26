#!/bin/sh
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at http://mozilla.org/MPL/2.0/.

# Builds an optimised Hyperfox for Windows x86_64 on Linux and packages it as a
# zip file. Run fetch-windows-sdk.sh first.

set -eu

cd "$(dirname "$0")/../.."
export MOZCONFIG="$PWD/hyperfox/config/mozconfig.windows-release"
export WINEDEBUG=-all
# Wine 9 aborts if this is set.
unset TMPDIR
objdir="$PWD/obj-hyperfox-windows"

./mach build
hyperfox/scripts/install-native.sh "$objdir"
# `mach package` would go on to the installer, which needs NSIS.
make -s -C "$objdir/browser/installer" make-package-internal
ls -lh "$objdir"/dist/hyperfox-*.win64.zip
