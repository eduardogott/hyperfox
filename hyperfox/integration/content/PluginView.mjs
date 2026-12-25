/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

// These match sdk/rust/src/protocol.rs.
const MAX_SIZE = 4096;
const SLOT_LEN = MAX_SIZE * MAX_SIZE * 4;
const BUTTONS = ["primary", "middle", "secondary"];

const LINE_HEIGHT = 16;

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
   * @param {string} framesPath Path of the shared memory.
   * @param {Function} send Sends an event to the plugin.
   */
  start(framesPath, send) {
    this.#frames = framesPath;
    this.#send = send;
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
    ]) {
      this.#textInput.addEventListener(type, this);
    }
    this.#textInput.focus();
  }

  close() {
    this.closed = true;
    this.#resizeObserver?.disconnect();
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

  async onFrame({ slot, width, height }) {
    let bytes;
    try {
      bytes = await IOUtils.read(this.#frames, {
        offset: slot * SLOT_LEN,
        maxBytes: width * height * 4,
      });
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
      case "pointerdown":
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
    }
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
    let { key, ctrlKey, shiftKey, altKey, metaKey } = event;
    let isShortcut = ctrlKey || altKey || metaKey;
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
}
