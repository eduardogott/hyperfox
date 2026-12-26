# Privacy and telemetry

**This browser still makes automatic connections**, listed below. What it doesn't do
is upload telemetry or crash reports. Statements marked
*observed* come from the audit at the end; the rest from reading the source.

## How collection is disabled

| What | At build time | Default preferences |
| --- | --- | --- |
| Telemetry (legacy) | `MOZ_TELEMETRY_REPORTING` empty and `MOZILLA_OFFICIAL` unset: `TelemetrySend` refuses to send | Upload off, server address blanked, pings and archive off |
| Telemetry (Glean) | Without `MOZILLA_OFFICIAL`, Glean is compiled with `glean_disable_upload` | `datareporting.healthreport.uploadEnabled` false |
| Usage ping | `MOZ_SERVICES_HEALTHREPORT` off | `datareporting.usage.uploadEnabled` false |
| Aggregated reports (DAP) | – | Ad attribution off, server addresses blanked. They don't check the telemetry preferences, so this matters |
| Crash reports | `--disable-crashreporter`, no report address | Submission preferences off |
| Default browser agent (Windows) | `--disable-default-browser-agent` in `mozconfig.windows-release` | – |
| Studies and rollouts | – | Off. Rollouts have a switch of their own that ignores the telemetry setting |
| Remote messages, UI tours, system add-ons | – | Off |
| Ads, sponsored and recommended content, remote widgets | – | Off |
| Personalised add-on recommendations, daily add-on list, IP geolocation | – | Off |

Firefox still *records* some metrics in memory and in the profile (Glean's database,
for instance). They stay on the computer. `about:telemetry` shows them, and deleting
`datareporting/` from the profile while the browser is closed removes them.

Telemetry has no opt-in, because nothing here could receive it. If a server ever
exists, telemetry and crash reports need separate prompts that default to no.

**Never set `MOZILLA_OFFICIAL` or `MOZ_TELEMETRY_REPORTING`.** They'd enable the
upload code again. `browser_privacy_defaults.js` checks the resulting build.

## Connections made without user action

| Host | Purpose | Kept because | Sends | To turn off |
| --- | --- | --- | --- | --- |
| `firefox.settings.services.mozilla.com`, `firefox-settings.mozilla-backup.org` *(observed)* | Remote Settings: certificate revocation, add-on blocklist, tracking protection lists, search engines | **Security** | Names and versions of data sets | Don't |
| `firefox-portal-detection.com` *(observed)* | Detects Wi-Fi login pages and IPv4/IPv6 connectivity | Function | Nothing beyond the request | `network.captive-portal-service.enabled`, `network.connectivity-service.enabled` |
| `push.services.mozilla.com` *(observed)* | Web push notifications | Function | Random identifier, subscriptions | `dom.push.connection.enabled` |
| `aus5.mozilla.org`, `ciscobinary.openh264.org`, `update.googleapis.com`, and as mirrors `edgedl.me.gvt1.com` and `www.google.com` *(observed)* | OpenH264 and Widevine downloads and updates | Security updates for media plugins | Version, platform | `media.gmp-provider.enabled` |
| `versioncheck*.addons.mozilla.org` | Updates of installed extensions | **Security** | Extension ids and versions, browser version | `extensions.update.enabled` |
| `shavar.services.mozilla.com` | Tracking protection lists | Privacy | List versions | – |
| `safebrowsing.googleapis.com` | Phishing and malware lists | **Security**, but needs an API key; see below | Hash prefixes | `browser.safebrowsing.*` |
| Certificate authorities | OCSP, in some cases | **Security** | Certificate serial number | Don't |

The Remote Settings requests include Mozilla's list of experiments, which Firefox
downloads even with studies and rollouts off. Nothing is sent about the user and
nothing is enrolled.

## Connections that follow from something the user does

Search suggestions (the search engine; `browser.search.suggest.enabled`), DNS over
HTTPS where Firefox enables it (`network.trr.mode`), Firefox Accounts and Sync once
signed in, translation and AI models when used, add-on pages, geolocation when a site
is allowed to ask for it, and `mitmdetection.services.mozilla.com` after certain
certificate errors. Plugins make whatever connections they like.

## Open issues

- **Safe Browsing isn't working** in this build, because it has no Google API key. It
  protects users, so get a key or choose another source before distributing builds.
- Decide whether push should connect before a site first asks for it.

## Audit

Method, on 25 December 2026, Linux: the browser started with a fresh profile, behind
a local proxy that logged every request and refused it, and stayed idle for 150
seconds. The same build ran again without `00-hyperfox.js`.

| Host | Hyperfox | Without our preferences |
| --- | :---: | :---: |
| `firefox.settings.services.mozilla.com`, `firefox-settings.mozilla-backup.org` | yes | yes |
| `push.services.mozilla.com` | yes | yes |
| `firefox-portal-detection.com` | yes | yes |
| `aus5.mozilla.org`, `ciscobinary.openh264.org`, `update.googleapis.com` | yes | yes |
| `ads.mozilla.org` | – | yes |
| `location.services.mozilla.com` | – | yes |
| `merino.services.mozilla.com` | – ¹ | yes |
| `services.addons.mozilla.org` | – | yes |
| `www.mozilla.org` | – | yes |
| `incoming.telemetry.mozilla.org` | – | – ² |

¹ The first run contacted it once, for the new tab page's remote widgets. They are now
off, and a 25 second run confirmed it; the request had come after 3 seconds.
² Uploading is disabled by the build, not by the preferences.

The packaged release build, idle for 100 seconds with a fresh profile, contacted only
hosts marked "yes" in the Hyperfox column.

The Windows package, idle for 110 seconds with a fresh profile under Wine 9, contacted
the same hosts and the two mirrors for Widevine that the table above names. It hasn't
been audited on Windows itself, which also makes connections of its own for programs,
such as SmartScreen's checks of downloaded files.

What this doesn't show: requests that only follow a successful response, daily or
weekly timers, anything triggered by browsing, and other platforms. Repeat it with
working network access, over a day, before making any public claim.
