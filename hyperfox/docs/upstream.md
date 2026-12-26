# Upstream, licensing and trademarks

## Changes to upstream files

Keep this list complete. `git diff <upstream commit> -- . ':!hyperfox' ':!CLAUDE.md' ':!.github'`
shows the current state.

| File | Change | Reason |
| --- | --- | --- |
| `browser/moz.build` | Adds `/hyperfox/integration` to `DIRS` | Builds our code |
| `browser/moz.configure` | `MOZ_APP_PROFILE` set to `.hyperfox` or `hyperfox` | Otherwise profiles share a directory with an installed Firefox. It can't be set from a mozconfig |
| `browser/installer/package-manifest.in` | Three entries | Packages the preferences, host and plugins |
| `browser/moz.configure` | `MOZ_SERVICES_HEALTHREPORT` implied `False` instead of `True` | It is what turns data upload on by default, and no mozconfig can override it |

`.github/workflows/hyperfox-windows.yml` is the only file of ours outside `hyperfox/` and
`CLAUDE.md`, because GitHub looks for it there.

## Following Firefox

- Mozilla's changes arrive from `https://github.com/mozilla-firefox/firefox`. The
  current base is a snapshot of the development branch (164.0a1). That is fine for
  a prototype but **not for daily use**: it has the newest bugs and no stable
  security releases.
- **Proposal:** before phase 1 ends, move to a release branch. ESR gets security
  fixes for about a year without feature changes and costs least to maintain. The
  regular release is fresher but needs a merge every few weeks, plus dot releases.
- Merge rather than rebase published branches. With three patched files, conflicts
  should be rare; breakage in the internal APIs we call is likelier. Those are
  listed in section 2 of [architecture.md](architecture.md) and exercised by the
  browser tests.
- Security releases come first. If a merge breaks plugins, ship with
  `hyperfox.plugins.enabled` set to `false` rather than wait.
- Clones of this repository are shallow or lack upstream history; fetch upstream
  with full history before the first merge.

There is no update mechanism: `--disable-updater` is set because upstream's
updater would offer Mozilla's builds. Until we have one, users must update by hand,
which is a real security cost of distributing builds.

## Licensing

This is a summary, not legal advice.

- Firefox is under the MPL 2.0, which is per file: changes to upstream files stay
  under it, and anyone who gets a binary must be told where to get its source.
  Keep `about:license`, which carries the third-party notices.
- New files here use the MPL 2.0 too. Plugins are separate programs talking over a
  pipe, so they can have other licenses.
- The host and plugins link crates from crates.io (mostly MIT/Apache-2.0).
  `scripts/third-party-licenses.py` collects their notices, and packages contain the
  result as `native-plugins/THIRD-PARTY-LICENSES.txt`.
- Widevine and OpenH264 are downloaded from Google and Cisco under their own terms.
  Redistributing Widevine support in a fork may need Google's agreement.

## Trademarks

The MPL gives no rights to the names or logos of Mozilla and Firefox (see
`LICENSE`). Builds with modifications must not be distributed under them, so:

- never use `--enable-official-branding` or set `MOZILLA_OFFICIAL`;
- `hyperfox/branding/` sets the name. Its icon is the globe from upstream's
  `unofficial` branding, to be replaced by our own. It covers Linux and
  Windows, without an installer;
- the vendor, application id and user agent are still Firefox's. Add-ons and websites
  check them, so changing them breaks compatibility. "Firefox" in the user agent is
  common practice among forks;
- "Hyperfox" ends in "fox" and names a browser. Compare it with Mozilla's
  trademark guidelines, and search for existing products with that name, before
  publishing binaries.
