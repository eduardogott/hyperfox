/* Any copyright is dedicated to the Public Domain.
   http://creativecommons.org/publicdomain/zero/1.0/ */

"use strict";

const RED = [255, 0, 0, 255];
const GREEN = [0, 255, 0, 255];

add_setup(() => setUpPlugin({ approved: true }));

function waitForEvent(expected) {
  return TestUtils.waitForCondition(
    async () =>
      (await events()).some(event =>
        Object.entries(expected).every(([key, value]) => event[key] === value)
      ),
    `The plugin got ${JSON.stringify(expected)}`
  );
}

async function withPluginTab(task) {
  await IOUtils.remove(dataFile("events"), { ignoreAbsent: true });
  await BrowserTestUtils.withNewTab("about:blank", async browser => {
    await navigateToPlugin(browser, PLUGIN_URL);
    await waitForColor(browser, RED);
    await task(browser, browser.contentDocument.querySelector("canvas"));
  });
}

function waitForColor(browser, color) {
  return TestUtils.waitForCondition(() => {
    let canvas = browser.contentDocument.querySelector("canvas");
    let pixel = canvas
      .getContext("2d")
      .getImageData(canvas.width - 1, canvas.height - 1, 1, 1).data;
    return pixel.join() === color.join();
  }, `The plugin's picture is ${color}`);
}

add_task(async function test_shows_the_plugin_and_forwards_input() {
  await withPluginTab(async (browser, canvas) => {
    let window = browser.contentWindow;
    let scale = window.devicePixelRatio;
    let surface = canvas.parentElement.getBoundingClientRect();
    is(canvas.width, Math.round(surface.width * scale), "Fills the width");
    is(browser.contentTitle, "Test Plugin", "The tab is named after it");

    EventUtils.synthesizeMouse(canvas, 30, 20, {}, window);
    await waitForColor(browser, GREEN);
    let press = (await events()).find(e => e.type === "pointerButton");
    is(press.button, "primary", "The button is right");
    isfuzzy(press.x, 30 * scale, 1, "The horizontal position is right");
    isfuzzy(press.y, 20 * scale, 1, "The vertical position is right");
    is(canvas.style.cursor, "crosshair", "Only accepts cursor names");

    is(
      browser.contentDocument.activeElement.id,
      "view-text",
      "Clicking keeps the focus where text goes"
    );

    EventUtils.synthesizeWheel(
      canvas,
      5,
      5,
      { deltaY: 3, deltaMode: 1 },
      window
    );
    await waitForEvent({ type: "wheel", x: 5 * scale, deltaX: 0 });

    EventUtils.synthesizeKey("KEY_ArrowDown", {}, window);
    await waitForEvent({ type: "key", key: "ArrowDown", pressed: false });

    EventUtils.sendString("ç", window);
    await waitForEvent({ type: "text", text: "ç" });

    EventUtils.synthesizeCompositionChange(
      {
        composition: {
          string: "~",
          clauses: [
            { length: 1, attr: Ci.nsITextInputProcessor.ATTR_RAW_CLAUSE },
          ],
        },
        caret: { start: 1, length: 0 },
      },
      window
    );
    EventUtils.synthesizeComposition(
      { type: "compositioncommit", data: "ã" },
      window
    );
    await waitForEvent({ type: "text", text: "ã" });
    let texts = (await events()).filter(e => e.type === "text");
    Assert.deepEqual(
      texts.map(e => e.text),
      ["ç", "ã"],
      "Text arrives once, without what was being composed"
    );
  });
  await waitForEvent({ type: "stopped" });
});

add_task(async function test_copy_and_paste() {
  await withPluginTab(async (browser, canvas) => {
    let window = browser.contentWindow;
    // The last unit of the first message would be half of a character.
    let pasted = "olá\n" + "x".repeat(128 * 1024 - 5) + "🦊" + "y".repeat(1000);
    await SimpleTest.promiseClipboardChange(pasted, () =>
      Cc["@mozilla.org/widget/clipboardhelper;1"]
        .getService(Ci.nsIClipboardHelper)
        .copyString(pasted)
    );
    EventUtils.synthesizeKey("v", { accelKey: true }, window);
    await TestUtils.waitForCondition(
      async () => (await events()).filter(e => e.type === "paste").length === 2,
      "The plugin got the text in pieces"
    );
    let pieces = (await events()).filter(e => e.type === "paste");
    Assert.strictEqual(
      pieces.map(e => e.text).join(""),
      pasted,
      "Nothing is missing"
    );
    ok(!(await events()).some(e => e.type === "text"), "It isn't typed too");

    for (let [key, modifiers] of [
      ["c", { accelKey: true }],
      ["x", { accelKey: true }],
      ["KEY_Insert", { ctrlKey: true }],
      ["KEY_Delete", { shiftKey: true }],
    ]) {
      EventUtils.sendString("!", window);
      pasted += "!";
      await SimpleTest.promiseClipboardChange(pasted, () =>
        EventUtils.synthesizeKey(key, modifiers, window)
      );
    }
    EventUtils.synthesizeKey("KEY_Insert", { shiftKey: true }, window);
    await TestUtils.waitForCondition(
      async () => (await events()).filter(e => e.type === "paste").length === 4,
      "The other shortcut pastes too"
    );
    await waitForEvent({ type: "cut" });

    // The plugin tries to copy something without being asked.
    window.document.activeElement.blur();
    await SimpleTest.promiseClipboardChange(
      null,
      () => EventUtils.synthesizeWheel(canvas, 5, 5, { deltaY: -3 }, window),
      "text/plain",
      1000,
      true
    );
    await waitForEvent({ type: "wheel" });
  });
});

add_task(async function test_theme() {
  await SpecialPowers.pushPrefEnv({ set: [["ui.systemUsesDarkTheme", 0]] });
  await withPluginTab(async () => {
    let [first] = await events();
    Assert.deepEqual(first, { type: "theme", dark: false }, "Known up front");
    await SpecialPowers.pushPrefEnv({ set: [["ui.systemUsesDarkTheme", 1]] });
    await waitForEvent({ type: "theme", dark: true });
    await SpecialPowers.popPrefEnv();
  });
  await SpecialPowers.popPrefEnv();
});

add_task(async function test_resizing() {
  await withPluginTab(async (browser, canvas) => {
    let width = canvas.width - 100;
    canvas.parentElement.style.maxWidth = `${width / window.devicePixelRatio}px`;
    await TestUtils.waitForCondition(
      () => canvas.width === width,
      "The plugin drew the new size"
    );
  });
});

add_task(async function test_going_to_the_website() {
  await withPluginTab(async browser => {
    let loaded = BrowserTestUtils.browserLoaded(browser, false, PLUGIN_URL);
    browser.contentDocument.getElementById("view-open-website").click();
    await loaded;
    await waitForEvent({ type: "stopped" });
  });
  await withPluginTab(async browser => {
    let loaded = BrowserTestUtils.browserLoaded(browser, false, PLUGIN_URL);
    EventUtils.synthesizeKey("KEY_Enter", {}, browser.contentWindow);
    await loaded;
  });
});

add_task(async function test_tabs_have_instances_of_their_own() {
  await withPluginTab(async (first, canvas) => {
    await BrowserTestUtils.withNewTab("about:blank", async second => {
      await navigateToPlugin(second, PLUGIN_URL);
      await waitForColor(second, RED);
      EventUtils.synthesizeMouse(
        second.contentDocument.querySelector("canvas"),
        5,
        5,
        {},
        second.contentWindow
      );
      await waitForColor(second, GREEN);
    });
    ok(canvas.isConnected, "The first tab is still there");
    await waitForColor(first, RED);
  });
});

add_task(async function test_crash() {
  await withPluginTab(async browser => {
    EventUtils.synthesizeKey("KEY_Escape", {}, browser.contentWindow);
    let document = browser.contentDocument;
    await TestUtils.waitForCondition(
      () => !document.getElementById("target").hidden,
      "The page takes over"
    );
    is(
      document.l10n.getAttributes(document.getElementById("target-heading")).id,
      "hyperfox-stopped-heading",
      "It says what happened"
    );
    document.getElementById("open-plugin").click();
    await TestUtils.waitForCondition(
      () => !document.getElementById("view").hidden,
      "The plugin is back"
    );
    await waitForColor(browser, RED);
  });
});
