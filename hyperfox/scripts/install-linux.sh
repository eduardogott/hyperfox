#!/bin/sh
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at http://mozilla.org/MPL/2.0/.

# Installs a packaged Hyperfox for the current user and adds it to the
# application menu. Usage: install-linux.sh hyperfox-VERSION.tar.xz

set -eu

archive="${1:?usage: install-linux.sh hyperfox-VERSION.tar.xz}"
app="$HOME/.local/opt/hyperfox"
menu="${XDG_DATA_HOME:-$HOME/.local/share}/applications"

if [ -e "$app" ]; then
  echo "error: $app already exists; close Hyperfox and move it away first" >&2
  exit 1
fi

mkdir -p "$HOME/.local/opt" "$menu"
tar -xf "$archive" -C "$HOME/.local/opt"
cat > "$menu/hyperfox.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Hyperfox
GenericName=Web Browser
Exec="$app/hyperfox" %u
Icon=$app/browser/chrome/icons/default/default128.png
Categories=Network;WebBrowser;
MimeType=text/html;application/xhtml+xml;x-scheme-handler/http;x-scheme-handler/https;
StartupNotify=true
StartupWMClass=hyperfox
Actions=new-window;new-private-window;

[Desktop Action new-window]
Name=New Window
Exec="$app/hyperfox" --new-window

[Desktop Action new-private-window]
Name=New Private Window
Exec="$app/hyperfox" --private-window
DESKTOP
echo "Installed to $app"
