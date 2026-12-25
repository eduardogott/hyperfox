/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

import { AppConstants } from "resource://gre/modules/AppConstants.sys.mjs";
import { XPCOMUtils } from "resource://gre/modules/XPCOMUtils.sys.mjs";

const lazy = XPCOMUtils.declareLazy({
  AsyncShutdown: "resource://gre/modules/AsyncShutdown.sys.mjs",
  BrowserWindowTracker: "resource:///modules/BrowserWindowTracker.sys.mjs",
  NativeHost: "moz-src:///hyperfox/integration/NativeHost.sys.mjs",
  enabled: { pref: "hyperfox.plugins.enabled", default: false },
});

const PREF_APPROVED = "hyperfox.plugins.approved";
const PREF_DISABLED = "hyperfox.plugins.disabled";
const PREF_EXTRA_DIR = "hyperfox.plugins.extraDir";
const PREF_HOST_PATH = "hyperfox.host.path";

const REQUEST_TOPIC = "http-on-modify-request";
const DISCARDED_TOPIC = "browsing-context-discarded";
const MAX_HOST_RESTARTS = 3;

/** How well the host isolates plugins, from worst to best. */
const SANDBOX_LEVELS = ["none", "partial", "full"];

/**
 * @typedef {object} Plugin
 * @property {string} id Reverse-DNS identifier.
 * @property {string} name Display name.
 * @property {string} version Semantic version.
 * @property {string} description One-line summary, possibly empty.
 * @property {string[]} matches The URL patterns it asks to handle.
 * @property {string[]} permissions What the sandbox lets it use.
 * @property {MatchPatternSet} patterns `matches`, compiled.
 * @property {string} display "tab" or "window".
 * @property {string} sandbox One of SANDBOX_LEVELS.
 * @property {boolean} running Whether an instance with a window is up.
 */

/**
 * @typedef {object} TabState
 * @property {Set<string>} bypassed
 *   Plugins whose addresses load as web pages in this tab.
 * @property {?object} navigation
 *   The intercepted navigation: its url, principal and whether a user caused it.
 */

/**
 * Routes top-level navigations to native plugins. See
 * hyperfox/docs/architecture.md.
 */
export const NativePlugins = new (class {
  /** Notified without data whenever something about:hyperfox shows changes. */
  CHANGED_TOPIC = "hyperfox-plugins-changed";

  /** @type {Map<string, Plugin>} */
  #plugins = new Map();
  #rejected = [];
  #host = null;
  #hostRestarts = 0;
  #observing = false;
  #stopping = false;

  /**
   * Keyed by browserId, which survives process switches and moving the tab to
   * another window.
   *
   * @type {Map<number, TabState>}
   */
  #tabs = new Map();

  /**
   * The views of plugins shown in tabs, and their tabs, by instance id.
   *
   * @type {Map<number, {view: PluginView, browser: MozBrowser}>}
   */
  #views = new Map();

  /** The browserId of the tab each plugin was last opened from. */
  #lastTab = new Map();

  async init() {
    // Upstream's tests navigate to example.org a lot; ours call reload().
    if (lazy.enabled && !Cu.isInAutomation) {
      await this.#startHost();
    }
  }

  /** Restarts the host, which looks for plugins again. */
  async reload() {
    await this.#stopHost();
    this.#stopping = false;
    this.#hostRestarts = 0;
    await this.#startHost();
  }

  async uninit() {
    this.#stopping = true;
    let stopped = this.#stopHost();
    lazy.AsyncShutdown.profileBeforeChange.addBlocker(
      "NativePlugins: stop the native host",
      stopped
    );
    await stopped;
  }

  /** @returns {object[]} Installed plugins, for display. */
  list() {
    return Array.from(this.#plugins.values(), plugin => ({
      ...plugin,
      enabled: !this.#isDisabled(plugin),
    }));
  }

  /** @returns {object[]} Plugin directories the host refused to load. */
  get rejected() {
    return this.#rejected;
  }

  /**
   * Describes what about:hyperfox should show for an address.
   *
   * @param {string} pluginId
   * @param {string} url
   * @param {MozBrowser} browser
   * @returns {?object} Null if the plugin can't handle the address.
   */
  getTarget(pluginId, url, browser) {
    let plugin = this.#plugins.get(pluginId);
    let uri = URL.canParse(url) ? Services.io.newURI(url) : null;
    if (!plugin || !uri || !this.#canHandle(plugin, uri)) {
      return null;
    }
    let navigation = this.#tabs.get(browser.browserId)?.navigation;
    return {
      plugin,
      approved: this.#isApproved(plugin),
      userInitiated: navigation?.url === url && navigation.userInitiated,
    };
  }

  // Remembers that the user accepts the plugin as it is now.
  approve(pluginId) {
    let approved = this.#readApproved();
    let { matches, permissions, sandbox } = this.#plugins.get(pluginId);
    approved[pluginId] = { matches, permissions, sandbox };
    Services.prefs.setStringPref(PREF_APPROVED, JSON.stringify(approved));
  }

  setEnabled(pluginId, enabled) {
    let disabled = this.#readDisabled();
    if (enabled) {
      disabled.delete(pluginId);
    } else {
      disabled.add(pluginId);
      this.#host?.close(pluginId);
    }
    Services.prefs.setStringPref(PREF_DISABLED, [...disabled].join(","));
    this.#notifyChanged();
  }

  /**
   * Shows an address in an approved plugin.
   *
   * @param {string} pluginId
   * @param {string} url
   * @param {MozBrowser} browser The tab the request comes from.
   * @param {?PluginView} view Where to show a plugin that belongs in a tab.
   */
  async open(pluginId, url, browser, view) {
    let plugin = this.#plugins.get(pluginId);
    if (!plugin || !this.#isApproved(plugin)) {
      throw new Error(`${pluginId} is not available`);
    }
    this.#lastTab.set(pluginId, browser.browserId);
    let host = this.#host;
    let { instanceId, frames } = await host.activate(pluginId, url);
    if (!frames) {
      plugin.running = true;
      this.#notifyChanged();
    } else if (view.closed) {
      host.closeInstance(instanceId);
    } else {
      this.#views.set(instanceId, { view, browser });
      view.start(frames, event => host.sendViewEvent(instanceId, event));
    }
  }

  /**
   * Stops the plugin in a view, even if it is still starting.
   *
   * @param {PluginView} view
   */
  closeView(view) {
    view.close();
    for (let [instanceId, entry] of this.#views) {
      if (entry.view === view) {
        this.#views.delete(instanceId);
        this.#host.closeInstance(instanceId);
      }
    }
  }

  /**
   * Loads an address as a normal web page, and keeps doing so for this plugin's
   * addresses in this tab.
   *
   * @param {?string} pluginId
   * @param {string} url
   * @param {MozBrowser} browser
   */
  openWebsite(pluginId, url, browser) {
    let tab = this.#getTab(browser);
    if (pluginId) {
      tab.bypassed.add(pluginId);
    }
    // Keep the principal of whoever started the navigation, so that a link from
    // another site doesn't get the privileges of an address the user typed.
    let triggeringPrincipal =
      tab.navigation?.url === url
        ? tab.navigation.triggeringPrincipal
        : Services.scriptSecurityManager.createNullPrincipal({});
    tab.navigation = null;
    browser.loadURI(Services.io.newURI(url), { triggeringPrincipal });
  }

  observe(subject, topic, data) {
    switch (topic) {
      case REQUEST_TOPIC:
        this.#onRequest(subject);
        break;
      case DISCARDED_TOPIC:
        if (data === "discard" && !subject.parent) {
          this.#tabs.delete(subject.browserId);
        }
        break;
    }
  }

  // This runs for every HTTP request, so the cheapest checks come first.
  #onRequest(channel) {
    if (!(channel instanceof Ci.nsIHttpChannel)) {
      return;
    }
    let { loadInfo } = channel;
    // Not `isDocument`, which is also true for speculative prefetches.
    if (
      loadInfo?.externalContentPolicyType !== Ci.nsIContentPolicy.TYPE_DOCUMENT
    ) {
      return;
    }
    let uri = channel.URI;
    let plugin = this.#findPlugin(uri);
    if (!plugin || !this.#isInterceptable(channel)) {
      return;
    }
    let browser = this.#getTabBrowser(loadInfo.targetBrowsingContext);
    if (!browser) {
      return;
    }
    let tab = this.#getTab(browser);
    if (tab.bypassed.has(plugin.id)) {
      return;
    }

    let { triggeringPrincipal } = loadInfo;
    tab.navigation = {
      url: uri.spec,
      triggeringPrincipal,
      userInitiated:
        triggeringPrincipal.isSystemPrincipal ||
        loadInfo.loadTriggeredFromExternal ||
        loadInfo.hasValidUserGestureActivation,
    };
    // Otherwise HTTPS-First takes the cancellation of a request it upgraded for
    // a failure and retries over plain HTTP.
    loadInfo.httpsOnlyStatus &= ~Ci.nsILoadInfo.HTTPS_ONLY_UPGRADED_HTTPS_FIRST;
    channel.cancel(Cr.NS_BINDING_ABORTED);

    let params = new URLSearchParams({ plugin: plugin.id, url: uri.spec });
    Services.tm.dispatchToMainThread(() => {
      if (browser.isConnected) {
        browser.loadURI(Services.io.newURI(`about:hyperfox?${params}`), {
          triggeringPrincipal:
            Services.scriptSecurityManager.getSystemPrincipal(),
        });
      }
    });
  }

  // Leaves form submissions and anything that looks like a sign-in flow to the
  // web page.
  #isInterceptable(channel) {
    let { loadInfo } = channel;
    let context = loadInfo.targetBrowsingContext;
    return (
      channel.requestMethod === "GET" &&
      !loadInfo.redirectChain.length &&
      context &&
      !context.parent &&
      !context.opener
    );
  }

  // Returns the <browser> if it is a tab whose addresses may be routed.
  #getTabBrowser(browsingContext) {
    let browser = browsingContext.embedderElement;
    // Plugins can't tell private or container tabs apart from normal ones.
    let { privateBrowsingId, userContextId } = browsingContext.originAttributes;
    if (!browser || privateBrowsingId || userContextId) {
      return null;
    }
    return browser.documentGlobal.gBrowser?.getTabForBrowser(browser)
      ? browser
      : null;
  }

  #findPlugin(uri) {
    for (let plugin of this.#plugins.values()) {
      if (!this.#isDisabled(plugin) && this.#canHandle(plugin, uri)) {
        return plugin;
      }
    }
    return null;
  }

  #canHandle(plugin, uri) {
    // Match patterns ignore ports, but another port is another origin.
    return (
      uri.scheme === "https" &&
      uri.port === -1 &&
      !uri.hasUserPass &&
      plugin.patterns.matches(uri)
    );
  }

  #getTab({ browserId }) {
    return this.#tabs.getOrInsertComputed(browserId, () => ({
      bypassed: new Set(),
      navigation: null,
    }));
  }

  #isDisabled(plugin) {
    return this.#readDisabled().has(plugin.id);
  }

  #readDisabled() {
    let ids = Services.prefs.getStringPref(PREF_DISABLED, "");
    return new Set(ids.split(",").filter(Boolean));
  }

  // An updated plugin can't widen what the user approved, and neither can a
  // session that isolates plugins less.
  #isApproved(plugin) {
    let approved = this.#readApproved()[plugin.id];
    return (
      !!approved &&
      plugin.matches.every(match => approved.matches.includes(match)) &&
      plugin.permissions.every(p => approved.permissions.includes(p)) &&
      SANDBOX_LEVELS.indexOf(plugin.sandbox) >=
        SANDBOX_LEVELS.indexOf(approved.sandbox)
    );
  }

  #readApproved() {
    try {
      return JSON.parse(Services.prefs.getStringPref(PREF_APPROVED, "{}"));
    } catch (e) {
      console.error(e);
      return {};
    }
  }

  async #stopHost() {
    let host = this.#host;
    this.#clearHost();
    await host?.stop();
  }

  #clearHost() {
    this.#stopObserving();
    this.#host = null;
    this.#plugins = new Map();
    for (let { view } of this.#views.values()) {
      view.onExit();
    }
    this.#views.clear();
  }

  async #startHost() {
    let host = new lazy.NativeHost({
      onMessage: message => this.#onHostMessage(message),
      onExit: () => {
        if (this.#host === host) {
          this.#onHostExit();
        }
      },
    });
    let binDir = Services.dirsvc.get("GreBinD", Ci.nsIFile).path;
    let exe = AppConstants.platform == "win" ? ".exe" : "";
    let command =
      Services.prefs.getStringPref(PREF_HOST_PATH, "") ||
      PathUtils.join(binDir, `hyperfox-host${exe}`);
    let args = [
      "--data-dir",
      PathUtils.join(PathUtils.profileDir, "native-plugins"),
      "--plugin-dir",
      PathUtils.join(binDir, "native-plugins"),
    ];
    let extraDir = Services.prefs.getStringPref(PREF_EXTRA_DIR, "");
    if (extraDir) {
      args.push("--plugin-dir", extraDir);
    }

    let hello;
    try {
      hello = await host.start(command, args);
    } catch (e) {
      console.error("Native plugins are unavailable:", e);
      return;
    }
    if (this.#stopping) {
      await host.stop();
      return;
    }
    this.#host = host;
    this.#rejected = hello.rejected;
    this.#plugins = new Map();
    for (let info of hello.plugins) {
      try {
        let patterns = this.#compilePatterns(info.matches);
        this.#plugins.set(info.id, { ...info, patterns, running: false });
      } catch (e) {
        this.#rejected.push({ directory: info.id, reason: e.message });
      }
    }
    for (let { directory, reason } of this.#rejected) {
      console.warn(`Ignoring native plugin ${directory}: ${reason}`);
    }
    if (this.#plugins.size) {
      this.#startObserving();
    }
    this.#notifyChanged();
  }

  #compilePatterns(matches) {
    for (let match of matches) {
      let host = match.match(/^https:\/\/\*\.([^/]+)\//)?.[1];
      // Throws for a public suffix, which would span unrelated sites.
      if (host) {
        Services.eTLD.getBaseDomainFromHost(host);
      }
    }
    return new MatchPatternSet(matches);
  }

  #onHostMessage(message) {
    switch (message.type) {
      case "openInBrowser":
        this.#onOpenInBrowser(message);
        break;
      case "frame":
        this.#views.get(message.instanceId)?.view.onFrame(message);
        break;
      case "cursor":
        this.#views.get(message.instanceId)?.view.onCursor(message.name);
        break;
      case "pluginExited": {
        let shown = this.#views.get(message.instanceId);
        this.#views.delete(message.instanceId);
        shown?.view.onExit();
        let plugin = this.#plugins.get(message.pluginId);
        if (plugin) {
          plugin.running = false;
          this.#notifyChanged();
        }
        if (!message.clean) {
          console.warn(
            `Native plugin ${message.pluginId} stopped unexpectedly`
          );
        }
        break;
      }
    }
  }

  #onOpenInBrowser({ pluginId, instanceId, url }) {
    let uri = Services.io.newURI(url);
    if (!uri.schemeIs("https") && !uri.schemeIs("http")) {
      return;
    }
    if (this.#plugins.get(pluginId)?.display === "tab") {
      let shown = this.#views.get(instanceId);
      if (shown) {
        this.openWebsite(pluginId, url, shown.browser);
      }
      return;
    }
    // Replace the page that stands in for the plugin, if it is still there.
    let id = this.#lastTab.get(pluginId);
    for (let window of lazy.BrowserWindowTracker.orderedWindows) {
      let browser = window.gBrowser.browsers.find(b => b.browserId === id);
      if (browser?.currentURI.spec.startsWith("about:hyperfox?")) {
        window.gBrowser.selectedTab = window.gBrowser.getTabForBrowser(browser);
        window.focus();
        this.openWebsite(pluginId, url, browser);
        return;
      }
    }
    let window = lazy.BrowserWindowTracker.getTopWindow({ private: false });
    if (window) {
      let { linkedBrowser } = window.gBrowser.addTab("about:blank", {
        inBackground: false,
        triggeringPrincipal: Services.scriptSecurityManager.createNullPrincipal(
          {}
        ),
      });
      window.focus();
      this.openWebsite(pluginId, url, linkedBrowser);
    }
  }

  async #onHostExit() {
    this.#clearHost();
    this.#notifyChanged();
    if (this.#hostRestarts++ < MAX_HOST_RESTARTS) {
      console.warn("The native host exited unexpectedly; restarting it");
      await this.#startHost();
    }
  }

  #startObserving() {
    if (!this.#observing) {
      this.#observing = true;
      Services.obs.addObserver(this, REQUEST_TOPIC);
      Services.obs.addObserver(this, DISCARDED_TOPIC);
    }
  }

  #stopObserving() {
    if (this.#observing) {
      this.#observing = false;
      Services.obs.removeObserver(this, REQUEST_TOPIC);
      Services.obs.removeObserver(this, DISCARDED_TOPIC);
    }
  }

  #notifyChanged() {
    Services.obs.notifyObservers(null, this.CHANGED_TOPIC);
  }
})();
