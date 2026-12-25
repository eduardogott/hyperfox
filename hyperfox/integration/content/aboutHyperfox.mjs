/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

const { NativePlugins } = ChromeUtils.importESModule(
  "moz-src:///hyperfox/integration/NativePlugins.sys.mjs"
);

const browser = window.browsingContext.embedderElement;
const params = new URLSearchParams(document.location.search);
const pluginId = params.get("plugin");
const url = params.get("url");

const $ = id => document.getElementById(id);

function renderTarget({ plugin, approved, sandbox }) {
  let state = "ready";
  if (!approved) {
    state = "approve";
  } else if (plugin.running) {
    state = "running";
  }
  let { host } = new URL(url);
  document.l10n.setAttributes(
    $("target-heading"),
    `hyperfox-${state}-heading`,
    { name: plugin.name, host }
  );
  document.l10n.setAttributes($("target-note"), `hyperfox-${state}-note`, {
    name: plugin.name,
    sites: plugin.matches.join(", "),
  });
  $("target-sandbox").hidden = approved;
  document.l10n.setAttributes(
    $("target-sandbox"),
    `hyperfox-sandbox-${sandbox}`,
    { name: plugin.name }
  );
  $("target-network").hidden = approved || sandbox === "none";
  document.l10n.setAttributes(
    $("target-network"),
    plugin.permissions.includes("network")
      ? "hyperfox-network-allowed"
      : "hyperfox-network-blocked"
  );
  document.l10n.setAttributes(
    $("open-plugin"),
    state === "running" ? "hyperfox-show-window" : "hyperfox-open-plugin",
    { name: plugin.name }
  );
  $("target-url").textContent = url;
}

function renderPlugin(plugin) {
  let item = document.createElement("li");
  let toggle = document.createElement("moz-toggle");
  toggle.label = `${plugin.name} ${plugin.version}`;
  toggle.description = [plugin.description, ...plugin.matches].join(" · ");
  toggle.pressed = plugin.enabled;
  toggle.addEventListener("toggle", () =>
    NativePlugins.setEnabled(plugin.id, toggle.pressed)
  );
  item.append(toggle);
  return item;
}

function renderManage() {
  let plugins = NativePlugins.list();
  $("plugins").replaceChildren(...plugins.map(renderPlugin));
  $("no-plugins").hidden = plugins.length;
  $("rejected-section").hidden = !NativePlugins.rejected.length;
  $("rejected").replaceChildren(
    ...NativePlugins.rejected.map(({ directory, reason }) => {
      let item = document.createElement("li");
      item.textContent = `${directory}: ${reason}`;
      return item;
    })
  );
}

function render() {
  let target =
    pluginId && url ? NativePlugins.getTarget(pluginId, url, browser) : null;
  $("target").hidden = !target;
  $("manage").hidden = !!target;
  if (target) {
    renderTarget(target);
  } else {
    renderManage();
  }
  return target;
}

async function openPlugin() {
  $("open-plugin").disabled = true;
  try {
    await NativePlugins.open(pluginId, url, browser);
  } catch (e) {
    console.error(`Falling back to the website for ${pluginId}:`, e);
    NativePlugins.openWebsite(pluginId, url, browser);
  }
  $("open-plugin").disabled = false;
}

$("open-plugin").addEventListener("click", () => {
  NativePlugins.approve(pluginId);
  openPlugin();
});
$("open-website").addEventListener("click", () =>
  NativePlugins.openWebsite(pluginId, url, browser)
);

Services.obs.addObserver(render, NativePlugins.CHANGED_TOPIC);
window.addEventListener(
  "unload",
  () => Services.obs.removeObserver(render, NativePlugins.CHANGED_TOPIC),
  { once: true }
);

let target = render();
if (target?.approved && target.userInitiated) {
  openPlugin();
}
