/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

const PAGE_URL = "chrome://browser/content/hyperfox/aboutHyperfox.html";

/** Serves about:hyperfox. */
export class AboutHyperfox {
  QueryInterface = ChromeUtils.generateQI(["nsIAboutModule"]);

  // Without URI_SAFE_FOR_UNTRUSTED_CONTENT, web content can neither link to nor
  // embed the page.
  getURIFlags() {
    return (
      Ci.nsIAboutModule.ALLOW_SCRIPT | Ci.nsIAboutModule.IS_SECURE_CHROME_UI
    );
  }

  newChannel(uri, loadInfo) {
    let channel = Services.io.newChannelFromURIWithLoadInfo(
      Services.io.newURI(PAGE_URL),
      loadInfo
    );
    channel.originalURI = uri;
    return channel;
  }

  getChromeURI() {
    return Services.io.newURI(PAGE_URL);
  }
}
