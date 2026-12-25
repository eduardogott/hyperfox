/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

import { Subprocess } from "resource://gre/modules/Subprocess.sys.mjs";

const PROTOCOL_VERSION = 1;
const MAX_MESSAGE_LEN = 1024 * 1024;

/**
 * Runs the native host process and speaks the protocol described in
 * hyperfox/docs/protocol.md over its stdin and stdout.
 */
export class NativeHost {
  #process = null;
  #onMessage;
  #onExit;
  #nextRequestId = 1;
  #pendingActivations = new Map();

  /**
   * @param {object} callbacks
   * @param {Function} callbacks.onMessage
   *   Called with each message that isn't a reply to a request.
   * @param {Function} callbacks.onExit
   *   Called once when the connection ends, for whatever reason.
   */
  constructor({ onMessage, onExit }) {
    this.#onMessage = onMessage;
    this.#onExit = onExit;
  }

  /**
   * @param {string} command Absolute path of the host executable.
   * @param {string[]} args
   * @returns {Promise<object>} The host's `hello` message.
   */
  async start(command, args) {
    this.#process = await Subprocess.call({ command, arguments: args });
    let hello;
    try {
      this.#send({ type: "hello", protocolVersion: PROTOCOL_VERSION });
      hello = await this.#read();
      if (
        hello.type !== "hello" ||
        hello.protocolVersion !== PROTOCOL_VERSION
      ) {
        throw new Error("unexpected handshake from the native host");
      }
    } catch (e) {
      this.#process.kill();
      throw e;
    }
    this.#readLoop();
    return hello;
  }

  /**
   * Launches or activates a plugin. Rejects if it can't show the address.
   *
   * @param {string} pluginId
   * @param {string} url
   * @returns {Promise<object>} The host's `activated` message.
   */
  activate(pluginId, url) {
    let requestId = this.#nextRequestId++;
    let { promise, resolve, reject } = Promise.withResolvers();
    this.#pendingActivations.set(requestId, { resolve, reject });
    this.#send({ type: "activate", requestId, pluginId, url });
    return promise;
  }

  close(pluginId) {
    this.#send({ type: "close", pluginId });
  }

  closeInstance(instanceId) {
    this.#send({ type: "closeInstance", instanceId });
  }

  /**
   * @param {number} instanceId An instance shown in a tab.
   * @param {object} event See `ViewEvent` in sdk/rust/src/protocol.rs.
   */
  sendViewEvent(instanceId, event) {
    this.#send({ type: "view", instanceId, event });
  }

  /** Disconnects, which makes the host shut its plugins down and exit. */
  async stop() {
    await this.#process.stdin.close().catch(() => {});
    await this.#process.wait();
  }

  #send(message) {
    let body = new TextEncoder().encode(JSON.stringify(message));
    let frame = new Uint8Array(4 + body.length);
    new DataView(frame.buffer).setUint32(0, body.length, true);
    frame.set(body, 4);
    // A broken pipe also ends the read loop, which reports it.
    this.#process.stdin.write(frame.buffer).catch(() => {});
  }

  async #read() {
    let { stdout } = this.#process;
    let header = await stdout.read(4);
    let length = new DataView(header).getUint32(0, true);
    if (length > MAX_MESSAGE_LEN) {
      throw new Error("oversized message from the native host");
    }
    return stdout.readJSON(length);
  }

  async #readLoop() {
    try {
      while (true) {
        this.#dispatch(await this.#read());
      }
    } catch (e) {
      if (e.errorCode !== Subprocess.ERROR_END_OF_FILE) {
        console.error(e);
        this.#process.kill();
      }
    }
    for (let { reject } of this.#pendingActivations.values()) {
      reject(new Error("the native host exited"));
    }
    this.#pendingActivations.clear();
    this.#onExit();
  }

  #dispatch(message) {
    if (message.type !== "activated" && message.type !== "activateFailed") {
      this.#onMessage(message);
      return;
    }
    let request = this.#pendingActivations.get(message.requestId);
    this.#pendingActivations.delete(message.requestId);
    if (message.type === "activated") {
      request?.resolve(message);
    } else {
      request?.reject(new Error(message.message));
    }
  }
}
