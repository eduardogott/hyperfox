/* Any copyright is dedicated to the Public Domain.
   http://creativecommons.org/publicdomain/zero/1.0/ */

"use strict";

const { NativePlugins } = ChromeUtils.importESModule(
  "moz-src:///hyperfox/integration/NativePlugins.sys.mjs"
);

const PLUGIN_ID = "org.example.test";
const SITE = "https://example.org/browser/hyperfox/integration/test/browser/";
const PLUGIN_URL = SITE + "plugin.py";

const MANIFEST = `
manifest_version = 1
[plugin]
id = "${PLUGIN_ID}"
name = "Test Plugin"
version = "1.0.0"
[api]
min = 1
max = 1
[executable]
linux-x86_64 = "plugin.py"
linux-aarch64 = "plugin.py"
[[handlers]]
match = "https://example.org/*"
[permissions]
required = ["network"]
`;

const APPROVAL = {
  matches: ["https://example.org/*"],
  permissions: ["network"],
  sandbox: "none",
};

// Installs the test plugin and starts the host.
async function setUpPlugin({ approved = false } = {}) {
  let root = await IOUtils.createUniqueDirectory(
    PathUtils.tempDir,
    "native-plugins"
  );
  let directory = PathUtils.join(root, PLUGIN_ID);
  await IOUtils.makeDirectory(directory);
  await IOUtils.writeUTF8(
    PathUtils.join(directory, "plugin.toml"),
    MANIFEST
  );
  let executable = PathUtils.join(directory, "plugin.py");
  await IOUtils.copy(getTestFilePath("plugin.py"), executable);
  await IOUtils.setPermissions(executable, 0o755);

  await SpecialPowers.pushPrefEnv({
    set: [
      ["hyperfox.plugins.extraDir", root],
      [
        "hyperfox.plugins.approved",
        approved ? JSON.stringify({ [PLUGIN_ID]: APPROVAL }) : "{}",
      ],
      // Any bundled plugin would compete for example.org.
      ["hyperfox.plugins.disabled", "org.hyperfox.demo"],
    ],
  });
  await NativePlugins.reload();
  ok(
    NativePlugins.list().some(p => p.id === PLUGIN_ID),
    "The test plugin was discovered"
  );
  registerCleanupFunction(async () => {
    await NativePlugins.uninit();
    await IOUtils.remove(root, { recursive: true });
    await IOUtils.remove(dataFile(""), { recursive: true });
  });
}

function dataFile(name) {
  let directory = PathUtils.join(
    PathUtils.profileDir,
    "native-plugins",
    PLUGIN_ID
  );
  return name ? PathUtils.join(directory, name) : directory;
}

async function receivedUrls() {
  try {
    return (await IOUtils.readUTF8(dataFile("urls"))).trim().split("\n");
  } catch {
    return [];
  }
}

function pageFor(url) {
  return `about:hyperfox?${new URLSearchParams({ plugin: PLUGIN_ID, url })}`;
}

async function events() {
  try {
    let log = await IOUtils.readUTF8(dataFile("events"));
    return log.trim().split("\n").map(JSON.parse);
  } catch {
    return [];
  }
}

// Navigates like a user would and waits for the routed page.
async function navigateToPlugin(browser, url) {
  let loaded = BrowserTestUtils.browserLoaded(browser, false, pageFor(url));
  BrowserTestUtils.startLoadingURIString(browser, url);
  await loaded;
}

async function navigateToWebsite(browser, url) {
  let loaded = BrowserTestUtils.browserLoaded(browser, false, url);
  BrowserTestUtils.startLoadingURIString(browser, url);
  await loaded;
}
