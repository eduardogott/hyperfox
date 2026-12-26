/* Any copyright is dedicated to the Public Domain.
   http://creativecommons.org/publicdomain/zero/1.0/ */

"use strict";

// Same host as the plugin's, another origin.
// eslint-disable-next-line sdl/no-insecure-url
const INSECURE_URL = "http://example.org/";

function heading(browser) {
  return browser.contentDocument.l10n.getAttributes(
    browser.contentDocument.getElementById("target-heading")
  ).id;
}

async function clickAndLoad(browser, id, url) {
  let loaded = BrowserTestUtils.browserLoaded(browser, false, url);
  browser.contentDocument.getElementById(id).click();
  await loaded;
}

add_setup(() => setUpPlugin());

add_task(async function test_asks_before_first_use() {
  await BrowserTestUtils.withNewTab("about:blank", async browser => {
    await navigateToPlugin(browser, PLUGIN_URL);
    is(heading(browser), "hyperfox-approve-heading", "Approval is needed");
    Assert.deepEqual(await receivedUrls(), [], "The plugin wasn't started");

    browser.contentDocument.getElementById("open-plugin").click();
    await TestUtils.waitForCondition(
      async () => (await receivedUrls()).length,
      "The plugin starts"
    );
    ok(
      !browser.contentDocument.getElementById("view").hidden,
      "It is shown in the tab"
    );
    Assert.deepEqual(await receivedUrls(), [PLUGIN_URL], "It got the address");
  });
});

add_task(async function test_asks_again_when_more_is_at_stake() {
  let approval = JSON.parse(
    Services.prefs.getStringPref("hyperfox.plugins.approved")
  )[PLUGIN_ID];
  Assert.deepEqual(approval.permissions, ["network"], "Permissions are kept");
  let isApproved = async change => {
    await SpecialPowers.pushPrefEnv({
      set: [
        [
          "hyperfox.plugins.approved",
          JSON.stringify({ [PLUGIN_ID]: { ...APPROVAL, ...change } }),
        ],
      ],
    });
    let { approved } = NativePlugins.getTarget(
      PLUGIN_ID,
      PLUGIN_URL,
      gBrowser.selectedBrowser
    );
    await SpecialPowers.popPrefEnv();
    return approved;
  };
  ok(await isApproved({}), "Unchanged");
  ok(!(await isApproved({ matches: [] })), "More addresses");
  ok(!(await isApproved({ permissions: [] })), "More permissions");
  if (approval.sandbox !== "full") {
    ok(!(await isApproved({ sandbox: "full" })), "Less isolation");
    ok(!(await isApproved({ sandbox: "partial" })), "From an old version");
  }
});

add_task(async function test_activates_directly_once_approved() {
  await BrowserTestUtils.withNewTab("about:blank", async browser => {
    let url = PLUGIN_URL + "?second";
    await navigateToPlugin(browser, url);
    await TestUtils.waitForCondition(
      async () => (await receivedUrls()).includes(url),
      "The plugin got the address"
    );
  });
});

add_task(async function test_bypass_lasts_for_the_tab() {
  await BrowserTestUtils.withNewTab("about:blank", async browser => {
    await navigateToPlugin(browser, PLUGIN_URL);
    await clickAndLoad(browser, "open-website", PLUGIN_URL);
    await navigateToWebsite(browser, PLUGIN_URL + "?same-tab");
  });
  await BrowserTestUtils.withNewTab("about:blank", browser =>
    navigateToPlugin(browser, PLUGIN_URL)
  );
});

add_task(async function test_plugin_can_open_the_website() {
  await BrowserTestUtils.withNewTab("about:blank", async browser => {
    let url = PLUGIN_URL + "?open-original";
    let loaded = BrowserTestUtils.browserLoaded(browser, false, url);
    BrowserTestUtils.startLoadingURIString(browser, url);
    await loaded;
    ok((await receivedUrls()).includes(url), "Went through the plugin");
  });
});

add_task(async function test_other_addresses_are_untouched() {
  await SpecialPowers.pushPrefEnv({
    set: [["dom.security.https_first", false]],
  });
  await BrowserTestUtils.withNewTab("about:blank", async browser => {
    for (let url of [
      "https://example.com/",
      "https://test1.example.org/",
      INSECURE_URL,
    ]) {
      await navigateToWebsite(browser, url);
    }
  });
  await SpecialPowers.popPrefEnv();
});

add_task(async function test_address_upgraded_by_https_first() {
  await SpecialPowers.pushPrefEnv({
    set: [["dom.security.https_first", true]],
  });
  let requests = [];
  let observer = channel => {
    if (channel.QueryInterface(Ci.nsIHttpChannel).URI.spec === INSECURE_URL) {
      requests.push(INSECURE_URL);
    }
  };
  Services.obs.addObserver(observer, "http-on-before-connect");
  await BrowserTestUtils.withNewTab("about:blank", async browser => {
    let url = "https://example.org/";
    let loaded = BrowserTestUtils.browserLoaded(browser, false, pageFor(url));
    BrowserTestUtils.startLoadingURIString(browser, INSECURE_URL);
    await loaded;
    await TestUtils.waitForCondition(
      async () => (await receivedUrls()).includes(url),
      "The plugin got the secure address"
    );
    is(browser.currentURI.spec, pageFor(url), "The page stays");
  });
  Services.obs.removeObserver(observer, "http-on-before-connect");
  Assert.deepEqual(requests, [], "Nothing was requested over plain HTTP");
  await SpecialPowers.popPrefEnv();
});

add_task(async function test_redirects_into_the_site_are_untouched() {
  await BrowserTestUtils.withNewTab("about:blank", async browser => {
    let loaded = BrowserTestUtils.browserLoaded(browser, false, PLUGIN_URL);
    BrowserTestUtils.startLoadingURIString(
      browser,
      SITE.replace("example.org", "example.com") + "redirect.sjs?" + PLUGIN_URL
    );
    await loaded;
  });
});

add_task(async function test_subframes_are_untouched() {
  await BrowserTestUtils.withNewTab("https://example.com/", async browser => {
    await SpecialPowers.spawn(browser, [PLUGIN_URL], async url => {
      let frame = content.document.createElement("iframe");
      frame.src = url;
      let loaded = ContentTaskUtils.waitForEvent(frame, "load");
      content.document.body.append(frame);
      await loaded;
    });
    is(browser.currentURI.spec, "https://example.com/", "The tab stayed put");
  });
});

add_task(async function test_scripted_navigation_does_not_start_the_plugin() {
  await BrowserTestUtils.withNewTab("https://example.com/", async browser => {
    let url = PLUGIN_URL + "?scripted";
    let loaded = BrowserTestUtils.browserLoaded(browser, false, pageFor(url));
    SpecialPowers.spawn(browser, [url], target => {
      // Run by the page, because the code here has system privileges.
      let script = content.document.createElement("script");
      script.textContent = `location.href = "${target}"`;
      content.document.body.append(script);
    });
    await loaded;
    ok(!(await receivedUrls()).includes(url), "Waits for the user");
    is(heading(browser), "hyperfox-ready-heading", "The page is shown");
  });
});

add_task(async function test_link_opens_in_new_tab() {
  await BrowserTestUtils.withNewTab("https://example.com/", async browser => {
    let url = PLUGIN_URL + "?new-tab-link";
    await SpecialPowers.spawn(browser, [url], href => {
      let link = content.document.createElement("a");
      link.id = "link";
      link.href = href;
      link.target = "_blank";
      link.textContent = "link";
      content.document.body.prepend(link);
    });
    let opened = BrowserTestUtils.waitForNewTab(gBrowser, pageFor(url), true);
    await BrowserTestUtils.synthesizeMouseAtCenter("#link", {}, browser);
    let tab = await opened;
    await TestUtils.waitForCondition(
      async () => (await receivedUrls()).includes(url),
      "A clicked link reaches the plugin"
    );
    BrowserTestUtils.removeTab(tab);
  });
});

add_task(async function test_content_cannot_open_the_page() {
  await BrowserTestUtils.withNewTab("https://example.com/", async browser => {
    await SpecialPowers.spawn(browser, [pageFor(PLUGIN_URL)], url => {
      try {
        content.location.href = url;
      } catch (e) {
        // Blocked synchronously.
      }
    });
    await new Promise(resolve => executeSoon(resolve));
    is(browser.currentURI.spec, "https://example.com/", "Navigation refused");
  });
});

add_task(async function test_private_windows_are_untouched() {
  let window = await BrowserTestUtils.openNewBrowserWindow({ private: true });
  await navigateToWebsite(window.gBrowser.selectedBrowser, PLUGIN_URL);
  await BrowserTestUtils.closeWindow(window);
});

add_task(async function test_disabling() {
  NativePlugins.setEnabled(PLUGIN_ID, false);
  await BrowserTestUtils.withNewTab("about:blank", browser =>
    navigateToWebsite(browser, PLUGIN_URL)
  );
  NativePlugins.setEnabled(PLUGIN_ID, true);
  await BrowserTestUtils.withNewTab("about:blank", browser =>
    navigateToPlugin(browser, PLUGIN_URL)
  );
});

add_task(async function test_manage_page() {
  await BrowserTestUtils.withNewTab("about:hyperfox", async browser => {
    let toggles = [...browser.contentDocument.querySelectorAll("moz-toggle")];
    let toggle = toggles.find(t => t.label.startsWith("Test Plugin"));
    ok(toggle?.pressed, "The plugin is listed as enabled");
  });
});
