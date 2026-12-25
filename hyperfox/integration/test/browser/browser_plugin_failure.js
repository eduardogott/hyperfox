/* Any copyright is dedicated to the Public Domain.
   http://creativecommons.org/publicdomain/zero/1.0/ */

"use strict";

add_setup(() => setUpPlugin({ approved: true }));

add_task(async function test_falls_back_when_the_plugin_cannot_start() {
  await BrowserTestUtils.withNewTab("about:blank", browser =>
    navigateToWebsite(browser, PLUGIN_URL + "?fail-to-start")
  );
});

add_task(async function test_browser_survives_a_plugin_crash() {
  await BrowserTestUtils.withNewTab("about:blank", async browser => {
    await navigateToPlugin(browser, PLUGIN_URL + "?crash");
    let isRunning = () =>
      NativePlugins.list().find(p => p.id === PLUGIN_ID).running;
    await TestUtils.waitForCondition(
      async () =>
        (await receivedUrls()).includes(PLUGIN_URL + "?crash") && !isRunning(),
      "The crash was noticed"
    );
    await navigateToPlugin(browser, PLUGIN_URL + "?after-crash");
    await TestUtils.waitForCondition(isRunning, "The plugin was relaunched");
  });
});

add_task(async function test_missing_host_leaves_browsing_alone() {
  await SpecialPowers.pushPrefEnv({
    set: [["hyperfox.host.path", "/nonexistent/hyperfox-host"]],
  });
  await NativePlugins.reload();
  Assert.deepEqual(NativePlugins.list(), [], "No plugins are available");
  await BrowserTestUtils.withNewTab("about:blank", browser =>
    navigateToWebsite(browser, PLUGIN_URL)
  );
  await SpecialPowers.popPrefEnv();
});
