/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

/* global pref */

// Default preferences files load in reverse alphabetical order, so the name of
// this one makes it override firefox.js and firefox-branding.js.
//
// hyperfox/docs/privacy-telemetry.md explains the choices made here.

// ---- Native plugins ----

pref("hyperfox.plugins.enabled", true);
// Comma-separated plugin ids.
pref("hyperfox.plugins.disabled", "");
// JSON object: plugin id -> URL patterns the user approved.
pref("hyperfox.plugins.approved", "{}");
// Additional directory to look for plugins in.
pref("hyperfox.plugins.extraDir", "");
// Overrides the location of the host executable.
pref("hyperfox.host.path", "");

// ---- Telemetry ----
// Uploading is already compiled out (see mozconfig.common); these also stop
// local collection and keep defaults safe if a build option regresses.

pref("datareporting.healthreport.uploadEnabled", false);
pref("datareporting.policy.dataSubmissionEnabled", false);
pref("datareporting.usage.uploadEnabled", false);
pref("toolkit.telemetry.server", "data:,");
pref("toolkit.telemetry.archive.enabled", false);
pref("toolkit.telemetry.bhrPing.enabled", false);
pref("toolkit.telemetry.firstShutdownPing.enabled", false);
pref("toolkit.telemetry.newProfilePing.enabled", false);
pref("toolkit.telemetry.shutdownPingSender.enabled", false);
pref("browser.newtabpage.activity-stream.telemetry", false);
pref("browser.newtabpage.activity-stream.telemetry.privatePing.enabled", false);
pref("browser.search.serpEventTelemetryCategorization.enabled", false);
pref("identity.fxaccounts.telemetry.clientAssociationPing.enabled", false);
pref("identity.fxaccounts.telemetry.clientInfoPing.enabled", false);
pref("nimbus.telemetry.targetingContextEnabled", false);
// Aggregated ad attribution reports, which don't check the telemetry prefs.
pref(
  "browser.newtabpage.activity-stream.discoverystream.attribution.enabled",
  false
);
pref("toolkit.telemetry.dap.leader.url", "data:,");
pref("toolkit.telemetry.dap.helper.url", "data:,");

// ---- Crash reports ----

pref("browser.tabs.crashReporting.sendReport", false);
pref("browser.crashReports.unsubmittedCheck.enabled", false);

// ---- Studies, rollouts and remotely configured messages ----

pref("app.shield.optoutstudies.enabled", false);
pref("nimbus.rollouts.enabled", false);
pref(
  "browser.newtabpage.activity-stream.asrouter.providers.cfr",
  '{"id":"cfr","enabled":false}'
);
pref(
  "browser.newtabpage.activity-stream.asrouter.providers.message-groups",
  '{"id":"message-groups","enabled":false}'
);
pref(
  "browser.newtabpage.activity-stream.asrouter.providers.messaging-experiments",
  '{"id":"messaging-experiments","enabled":false}'
);
pref("browser.newtabpage.activity-stream.asrouter.useRemoteL10n", false);
pref("browser.newtabpage.activity-stream.asrouter.userprefs.cfr.addons", false);
pref(
  "browser.newtabpage.activity-stream.asrouter.userprefs.cfr.features",
  false
);
pref("browser.uitour.enabled", false);
// Mozilla-delivered add-ons for Firefox builds, not for ours.
pref("extensions.systemAddon.update.enabled", false);

// ---- Advertising and sponsored or recommended content ----

pref("browser.topsites.contile.enabled", false);
pref("browser.newtabpage.activity-stream.feeds.section.topstories", false);
pref("browser.newtabpage.activity-stream.feeds.system.topstories", false);
pref("browser.newtabpage.activity-stream.showSponsored", false);
pref("browser.newtabpage.activity-stream.showSponsoredTopSites", false);
pref("browser.newtabpage.activity-stream.showWeather", false);
pref("browser.newtabpage.activity-stream.system.showWeather", false);
pref("browser.newtabpage.activity-stream.unifiedAds.spocs.enabled", false);
pref("browser.newtabpage.activity-stream.unifiedAds.tiles.enabled", false);
pref(
  "browser.newtabpage.activity-stream.widgets.system.pictureOfTheDay.enabled",
  false
);
pref(
  "browser.newtabpage.activity-stream.widgets.system.weather.enabled",
  false
);
// Widgets whose contents are web pages from Mozilla and its partners.
pref(
  "browser.newtabpage.activity-stream.widgets.system.crossword.enabled",
  false
);
pref(
  "browser.newtabpage.activity-stream.widgets.system.horoscopes.enabled",
  false
);
pref(
  "browser.newtabpage.activity-stream.widgets.system.solitaire.enabled",
  false
);
pref("browser.newtabpage.activity-stream.widgets.system.travel.enabled", false);
pref(
  "browser.newtabpage.activity-stream.widgets.system.wrexhamAFC.enabled",
  false
);
pref("browser.urlbar.suggest.trending", false);
pref("browser.urlbar.trending.featureGate", false);

// ---- Background requests that aren't needed to browse ----

// Personalised add-on recommendations, which send a client id.
pref("browser.discovery.enabled", false);
pref("extensions.htmlaboutaddons.recommendations.enabled", false);
// Sends the list of installed add-ons once a day. Add-on updates and the
// blocklist don't depend on it.
pref("extensions.getAddons.cache.enabled", false);
// Geolocates the browser by IP address.
pref("browser.region.network.url", "");
pref("browser.region.update.enabled", false);
