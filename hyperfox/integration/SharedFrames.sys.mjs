/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org/MPL/2.0/. */

import { AppConstants } from "resource://gre/modules/AppConstants.sys.mjs";
import { ctypes } from "moz-src:///toolkit/components/ctypes/ctypes.sys.mjs";

const FILE_MAP_READ = 4;

/** Reads the memory as a file of the host. */
class LinuxFrames {
  #path;

  constructor(path) {
    this.#path = path;
  }

  async read(offset, length) {
    let bytes = await IOUtils.read(this.#path, { offset, maxBytes: length });
    if (bytes.length !== length) {
      throw new Error("the shared memory is too small");
    }
    return bytes;
  }

  close() {}
}

/** Maps the memory into this process. */
class WindowsFrames {
  #library = ctypes.open("kernel32.dll");
  #mapping;
  #view;

  constructor(name) {
    let open = this.#library.declare(
      "OpenFileMappingW",
      ctypes.winapi_abi,
      ctypes.voidptr_t,
      ctypes.uint32_t,
      ctypes.int,
      ctypes.char16_t.ptr
    );
    let map = this.#library.declare(
      "MapViewOfFile",
      ctypes.winapi_abi,
      ctypes.voidptr_t,
      ctypes.voidptr_t,
      ctypes.uint32_t,
      ctypes.uint32_t,
      ctypes.uint32_t,
      ctypes.size_t
    );
    this.#mapping = open(FILE_MAP_READ, 0, name);
    if (!this.#mapping.isNull()) {
      this.#view = map(this.#mapping, FILE_MAP_READ, 0, 0, 0);
    }
    if (!this.#view || this.#view.isNull()) {
      let error = ctypes.winLastError;
      this.close();
      throw new Error(`can't open the shared memory: ${error}`);
    }
  }

  // The host makes sure that whatever a frame covers exists.
  async read(offset, length) {
    if (!this.#library) {
      throw new Error("the shared memory was closed");
    }
    let memory = ctypes.cast(
      this.#view,
      ctypes.ArrayType(ctypes.uint8_t, offset + length).ptr
    ).contents;
    let pointer = ctypes.cast(
      memory.addressOfElement(offset),
      ctypes.ArrayType(ctypes.uint8_t, length).ptr
    );
    return pointer.contents.readTypedArray();
  }

  close() {
    if (!this.#library) {
      return;
    }
    let declare = name =>
      this.#library.declare(
        name,
        ctypes.winapi_abi,
        ctypes.int,
        ctypes.voidptr_t
      );
    if (this.#view && !this.#view.isNull()) {
      declare("UnmapViewOfFile")(this.#view);
    }
    if (!this.#mapping.isNull()) {
      declare("CloseHandle")(this.#mapping);
    }
    this.#library.close();
    this.#library = null;
  }
}

/**
 * Opens the memory a plugin draws into, which has to be closed again.
 *
 * @param {string} name What the host calls it.
 */
export function openSharedFrames(name) {
  return AppConstants.platform == "win"
    ? new WindowsFrames(name)
    : new LinuxFrames(name);
}
