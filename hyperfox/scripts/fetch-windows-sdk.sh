#!/bin/sh
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at http://mozilla.org/MPL/2.0/.

# Downloads what cross-compiling to Windows x86_64 on Linux needs: Microsoft's
# C++ libraries and SDK, about 1 GB, and DLLs from the Windows App SDK. Running
# it means accepting Microsoft's licenses for them.
# Usage: fetch-windows-sdk.sh [DIR]

set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
dir="${1:-$root/../hyperfox-windows-sdk}"
if [ -e "$dir" ]; then
  echo "error: $dir already exists" >&2
  exit 1
fi
work=$(mktemp -d)
trap 'rm -r "$work"' EXIT

# The versions upstream builds with, without the other architectures.
"$root/mach" python --virtualenv build - "$root/build/vs/vs2026.yaml" "$work/vs.yaml" <<'PYTHON'
import sys

import yaml

SKIPPED = ("arm64", "asan", ".x86.", "targetx86")
with open(sys.argv[1]) as file:
    packages = [
        package
        for package in yaml.safe_load(file)
        if not any(part in package["id"].lower() for part in SKIPPED)
    ]
with open(sys.argv[2], "w") as file:
    yaml.safe_dump(packages, file)
PYTHON
(cd "$work" && PYTHONPATH="$root/third_party/python/vsdownload" \
  "$root/mach" python --virtualenv build \
  "$root/taskcluster/scripts/misc/get_vs.py" "$work/vs.yaml" "$work/sdk")

# See windows-rs in taskcluster/kinds/fetch/toolchains.yml.
version=0.62.2
sha256=527fadee13e0c05939a6a05d5bd6eec6cd2e3dbd648b9f8e447c6518133d8580
curl -sSfLo "$work/windows.tar.gz" \
  "https://static.crates.io/crates/windows/windows-$version.crate"
echo "$sha256  $work/windows.tar.gz" | sha256sum -c --quiet
tar -xzf "$work/windows.tar.gz" -C "$work/sdk"
mv "$work/sdk/windows-$version" "$work/sdk/windows-rs"

# See windowsappsdk-redist in taskcluster/kinds/fetch/toolchains.yml.
version=2.7.0
sha256=326b47f40f051e767bfc83ce99c753c758bbba75a25f0a4febab8cd9ea8b5152
package=microsoft.windowsappsdk.runtime
curl -sSfo "$work/app-sdk.zip" \
  "https://api.nuget.org/v3-flatcontainer/$package/$version/$package.$version.nupkg"
echo "$sha256  $work/app-sdk.zip" | sha256sum -c --quiet
unzip -q "$work/app-sdk.zip" \
  tools/MSIX/win10-x64/Microsoft.WindowsAppRuntime.2.msix -d "$work"
# The list upstream has in taskcluster/scripts/misc/build-WindowsAppSDK.sh.
unzip -q "$work/tools/MSIX/win10-x64/Microsoft.WindowsAppRuntime.2.msix" \
  CoreMessagingXP.dll marshal.dll Microsoft.InputStateManager.dll \
  Microsoft.Internal.FrameworkUdk.dll Microsoft.UI.Composition.OSSupport.dll \
  Microsoft.UI.Input.dll Microsoft.UI.Windowing.Core.dll \
  Microsoft.UI.Windowing.dll Microsoft.WindowsAppRuntime.dll \
  Microsoft.WindowsAppRuntime.Insights.Resource.dll -d "$work/sdk/WindowsAppSDK"

mv "$work/sdk" "$dir"
echo "Installed to $dir"
