/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

const { openSharedFrames } = ChromeUtils.importESModule(
  "moz-src:///hyperfox/integration/SharedFrames.sys.mjs"
);

// These match sdk/rust/src/protocol.rs.
const MAX_SIZE = 4096;
const SLOT_LEN = MAX_SIZE * MAX_SIZE * 4;
const BUTTONS = ["primary", "middle", "secondary"];

const LINE_HEIGHT = 16;

/** Keeps messages below their maximum length, however the text is escaped. */
const PASTE_CHUNK_LEN = 128 * 1024;
const MAX_COPY_LEN = 64 * 1024 * 1024;

const { platform } = ChromeUtils.importESModule(
  "resource://gre/modules/AppConstants.sys.mjs"
).AppConstants;

/** How long after the user did something a plugin may change the clipboard. */
const COPY_TIMEOUT = 5000;

function clipboardCommand({ key, ctrlKey, shiftKey, altKey, metaKey }) {
  let isMac = platform === "macosx";
  let accel = isMac ? metaKey && !ctrlKey : ctrlKey && !metaKey;
  if (altKey) {
    return null;
  }
  if (accel && !shiftKey) {
    let commands = { c: "copy", x: "cut", v: "paste", insert: "copy" };
    return commands[key.toLowerCase()] ?? null;
  }
  if (shiftKey && !ctrlKey && !metaKey) {
    return { Delete: "cut", Insert: "paste" }[key] ?? null;
  }
  return null;
}

/**
 * Shows a plugin in part of a page. The plugin draws into shared memory, which
 * this copies to a canvas, and gets the user's input in return.
 */
export class PluginView {
  /** Whether the view went away. The plugin may outlive it for a moment. */
  closed = false;

  #container;
  #canvas;
  #context;
  #textInput;
  #onExit;
  #frames = null;
  #send = null;
  #resizeObserver = null;
  #hasInput = false;
  #darkMode = window.matchMedia("(prefers-color-scheme: dark)");
  #lastAction = -Infinity;
  #copied = "";

  /**
   * @param {HTMLElement} container
   * @param {Function} onExit Called if the plugin stops by itself.
   */
  constructor(container, onExit) {
    this.#container = container;
    this.#canvas = container.querySelector("canvas");
    this.#context = this.#canvas.getContext("2d", { alpha: false });
    this.#textInput = container.querySelector("textarea");
    this.#onExit = onExit;
  }

  /**
   * @param {string} framesName What the host calls the shared memory.
   * @param {Function} send Sends an event to the plugin.
   */
  start(framesName, send) {
    this.#frames = openSharedFrames(framesName);
    this.#send = send;
    this.#darkMode.addEventListener("change", this);
    this.#sendTheme();
    this.#resizeObserver = new ResizeObserver(([entry]) => {
      let [{ inlineSize, blockSize }] = entry.devicePixelContentBoxSize;
      if (inlineSize && blockSize) {
        this.#send({
          type: "resize",
          width: Math.min(inlineSize, MAX_SIZE),
          height: Math.min(blockSize, MAX_SIZE),
          scale: window.devicePixelRatio,
        });
        this.#startInput();
      }
    });
    this.#resizeObserver.observe(this.#container, {
      box: "device-pixel-content-box",
    });
  }

  // The plugin has to know its size first.
  #startInput() {
    if (this.#hasInput) {
      return;
    }
    this.#hasInput = true;
    for (let type of [
      "mousedown",
      "pointerdown",
      "pointerup",
      "pointermove",
      "pointerout",
      "wheel",
      "contextmenu",
    ]) {
      this.#canvas.addEventListener(type, this);
    }
    for (let type of [
      "focus",
      "blur",
      "keydown",
      "keyup",
      "input",
      "compositionend",
      "paste",
    ]) {
      this.#textInput.addEventListener(type, this);
    }
    this.#textInput.focus();
  }

  close() {
    this.closed = true;
    this.#resizeObserver?.disconnect();
    this.#darkMode.removeEventListener("change", this);
    this.#frames?.close();
  }

  onExit() {
    if (!this.closed) {
      this.close();
      this.#onExit();
    }
  }

  onCursor(cursor) {
    // Not anything that could load an image.
    if (/^[a-z-]+$/.test(cursor)) {
      this.#canvas.style.cursor = cursor;
    }
  }

  onCopy({ text, done }) {
    if (this.#copied.length + text.length > MAX_COPY_LEN) {
      console.warn("Ignoring what a native plugin copied: too long");
      this.#copied = "";
      return;
    }
    this.#copied += text;
    if (!done) {
      return;
    }
    let copied = this.#copied;
    this.#copied = "";
    let isAllowed =
      document.activeElement === this.#textInput &&
      document.hasFocus() &&
      performance.now() - this.#lastAction < COPY_TIMEOUT;
    if (isAllowed && copied) {
      Cc["@mozilla.org/widget/clipboardhelper;1"]
        .getService(Ci.nsIClipboardHelper)
        .copyString(copied);
    }
  }

  async onFrame({ slot, width, height }) {
    let bytes;
    try {
      bytes = await this.#frames.read(slot * SLOT_LEN, width * height * 4);
    } catch (e) {
      // The memory disappears together with the host.
      if (!this.closed) {
        console.error(e);
      }
      return;
    }
    if (this.closed) {
      return;
    }
    if (this.#canvas.width !== width || this.#canvas.height !== height) {
      this.#canvas.width = width;
      this.#canvas.height = height;
      this.#canvas.style.width = `${width / window.devicePixelRatio}px`;
      this.#canvas.style.height = `${height / window.devicePixelRatio}px`;
    }
    let pixels = new Uint8ClampedArray(
      bytes.buffer,
      bytes.byteOffset,
      bytes.length
    );
    this.#context.putImageData(new ImageData(pixels, width, height), 0, 0);
    // These don't run in background tabs, which pauses the plugin's drawing.
    requestAnimationFrame(() => {
      if (!this.closed) {
        this.#send({ type: "frameShown" });
      }
    });
  }

  handleEvent(event) {
    if (this.closed) {
      return;
    }
    switch (event.type) {
      case "mousedown":
        // Would take the focus away again.
        event.preventDefault();
        break;
      case "change":
        this.#sendTheme();
        break;
      case "pointerdown":
        this.#lastAction = performance.now();
        this.#textInput.focus();
        this.#canvas.setPointerCapture(event.pointerId);
        this.#sendButton(event, true);
        break;
      case "pointerup":
        this.#sendButton(event, false);
        break;
      case "pointermove":
        this.#send({ type: "pointerMove", ...this.#position(event) });
        break;
      case "pointerout":
        this.#send({ type: "pointerLeave" });
        break;
      case "wheel":
        this.#onWheel(event);
        break;
      case "contextmenu":
        event.preventDefault();
        break;
      case "focus":
      case "blur":
        this.#send({ type: "focus", focused: event.type === "focus" });
        break;
      case "keydown":
      case "keyup":
        this.#onKey(event);
        break;
      case "input":
      case "compositionend":
        this.#onText(event);
        break;
      case "paste":
        event.preventDefault();
        this.#onPaste(event.clipboardData.getData("text/plain"));
        break;
    }
  }

  #sendTheme() {
    this.#send({ type: "theme", dark: this.#darkMode.matches });
  }

  #position(event) {
    let scale = window.devicePixelRatio;
    return { x: event.offsetX * scale, y: event.offsetY * scale };
  }

  #sendButton(event, pressed) {
    let button = BUTTONS[event.button];
    if (button) {
      this.#send({
        type: "pointerButton",
        ...this.#position(event),
        button,
        pressed,
      });
    }
  }

  #onWheel(event) {
    // Leave zooming to the browser.
    if (event.ctrlKey || event.metaKey) {
      return;
    }
    event.preventDefault();
    let unit = window.devicePixelRatio;
    if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) {
      unit *= LINE_HEIGHT;
    } else if (event.deltaMode === WheelEvent.DOM_DELTA_PAGE) {
      unit *= this.#container.clientHeight;
    }
    this.#send({
      type: "wheel",
      ...this.#position(event),
      deltaX: event.deltaX * unit,
      deltaY: event.deltaY * unit,
    });
  }

  #onKey(event) {
    // The input method has it. Its result arrives as text.
    if (event.isComposing) {
      return;
    }
    this.#lastAction = performance.now();
    let { key, ctrlKey, shiftKey, altKey, metaKey } = event;
    let isShortcut = ctrlKey || altKey || metaKey;
    // The browser has nothing to copy, because the text is in the plugin.
    let command = clipboardCommand(event);
    if (command === "paste") {
      return;
    }
    if (command) {
      event.preventDefault();
      if (event.type === "keydown" && !event.repeat) {
        this.#send({ type: command });
      }
      return;
    }
    let isText = key.length === 1 || ["Dead", "Process"].includes(key);
    let isFunctionKey = /^F\d+$/.test(key);
    // The rest would move the focus or scroll.
    if (!isShortcut && !isText && !isFunctionKey) {
      event.preventDefault();
    }
    this.#send({
      type: "key",
      key: key.toWellFormed(),
      pressed: event.type === "keydown",
      repeat: event.repeat,
      ctrl: ctrlKey,
      shift: shiftKey,
      alt: altKey,
      meta: metaKey,
    });
  }

  #onText(event) {
    if (event.type === "input" && event.isComposing) {
      return;
    }
    let text = this.#textInput.value.toWellFormed();
    this.#textInput.value = "";
    if (text) {
      this.#send({ type: "text", text });
    }
  }

  #onPaste(pasted) {
    let text = pasted.toWellFormed();
    for (let start = 0; start < text.length; ) {
      let end = start + PASTE_CHUNK_LEN;
      // Don't split a character that consists of two units.
      if (/[\uD800-\uDBFF]/.test(text[end - 1])) {
        end--;
      }
      this.#send({ type: "paste", text: text.slice(start, end) });
      start = end;
    }
  }
}
