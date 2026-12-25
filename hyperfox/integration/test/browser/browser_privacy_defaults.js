/* Any copyright is dedicated to the Public Domain.
   http://creativecommons.org/publicdomain/zero/1.0/ */

"use strict";

add_task(function test_build_options() {
  ok(!AppConstants.MOZ_TELEMETRY_REPORTING, "Telemetry is compiled out");
  ok(!AppConstants.MOZ_CRASHREPORTER, "The crash reporter is compiled out");
  ok(!AppConstants.MOZ_DATA_REPORTING, "Nothing uploads data");
  ok(!Services.telemetry.isOfficialTelemetry, "Pings are never sent");
});

// The test profile overrides some of these, so look at the shipped defaults.
add_task(function test_default_prefs() {
  let defaults = Services.prefs.getDefaultBranch("");
  for (let name of [
    "app.shield.optoutstudies.enabled",
    "browser.crashReports.unsubmittedCheck.enabled",
    "browser.discovery.enabled",
    "browser.newtabpage.activity-stream.feeds.system.topstories",
    "browser.newtabpage.activity-stream.showSponsored",
    "browser.newtabpage.activity-stream.telemetry",
    "browser.tabs.crashReporting.sendReport",
    "browser.topsites.contile.enabled",
    "datareporting.healthreport.uploadEnabled",
    "datareporting.policy.dataSubmissionEnabled",
    "datareporting.usage.uploadEnabled",
    "nimbus.rollouts.enabled",
  ]) {
    is(defaults.getBoolPref(name), false, name);
  }
});
