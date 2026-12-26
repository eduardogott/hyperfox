# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at http://mozilla.org/MPL/2.0/.

hyperfox-title = Native plugins

## Variables:
##   $name (string) - Name of a native plugin, e.g. "Native Demo".
##   $host (string) - Host name of the address being opened, e.g. "example.org".
##   $sites (string) - List of the URL patterns a plugin handles.

hyperfox-approve-heading = Open { $host } in { $name }?
hyperfox-approve-note = { $name } is a program on this computer. If you allow it, it will open instead of these addresses from now on: { $sites }

hyperfox-sandbox-full = It runs isolated: it can’t open your files or control your other programs.
hyperfox-sandbox-none = It is not isolated: it can do anything your user account can. Allow it only if you trust it.
hyperfox-network-allowed = It can use the internet and your local network.
hyperfox-network-blocked = It can’t use the network.

hyperfox-stopped-heading = { $name } has stopped
hyperfox-stopped-note = You can open it again or go to the website.

hyperfox-ready-heading = Open { $host } in { $name }
hyperfox-ready-note = { $name } is not running.

hyperfox-open-plugin =
    .label = Open in { $name }
hyperfox-open-website =
    .label = Open original website

##

hyperfox-manage-heading = Native plugins
hyperfox-no-plugins = No native plugins are available.
hyperfox-rejected-heading = Plugins that could not be loaded
