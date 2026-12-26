#!/usr/bin/python3
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at http://mozilla.org/MPL/2.0/.

"""Plugin for the browser tests. Logs its events and changes color when clicked."""

import json
import os
import struct
import sys

FRAMES_FD = 3
SLOT_LEN = 4096 * 4096 * 4
COLORS = [b"\xff\x00\x00\xff", b"\x00\xff\x00\xff"]


def read():
    header = sys.stdin.buffer.read(4)
    if len(header) < 4:
        return None
    return json.loads(sys.stdin.buffer.read(struct.unpack("<I", header)[0]))


def send(message):
    body = json.dumps(message).encode()
    sys.stdout.buffer.write(struct.pack("<I", len(body)) + body)
    sys.stdout.buffer.flush()


def log(event):
    with open(os.path.join(init["dataDir"], "events"), "a") as file:
        file.write(json.dumps(event) + "\n")


init = read()
url = init["url"]
with open(os.path.join(init["dataDir"], "urls"), "a") as file:
    file.write(url + "\n")
if url.endswith("?fail-to-start"):
    sys.exit(1)
send({"type": "ready"})
if url.endswith("?crash"):
    os.abort()
if url.endswith("?open-original"):
    send({"type": "openInBrowser", "url": url})
text = ""
clicks = slot = 0
size = None
dirty = False
shown = True
while (message := read()) and message["type"] == "view":
    event = message["event"]
    if event["type"] == "frameShown":
        shown = True
    else:
        log(event)
    if event["type"] == "resize":
        size = event["width"], event["height"]
        dirty = True
    elif event["type"] == "pointerButton" and event["pressed"]:
        clicks += 1
        dirty = True
        send({"type": "cursor", "name": "url(https://example.org/)"})
        send({"type": "cursor", "name": "crosshair"})
    elif event["type"] == "key" and event["key"] == "Escape":
        os.abort()
    elif event["type"] == "key" and event["key"] == "Enter" and event["pressed"]:
        send({"type": "openInBrowser", "url": url})
    elif event["type"] in ("text", "paste"):
        text += event["text"]
    elif event["type"] in ("copy", "cut"):
        send({"type": "copy", "text": text[:1], "done": False})
        send({"type": "copy", "text": text[1:], "done": True})
    elif event["type"] == "wheel" and event["deltaY"] < 0:
        send({"type": "copy", "text": "unwanted", "done": True})
    if dirty and shown:
        pixels = COLORS[clicks % 2] * (size[0] * size[1])
        os.pwrite(FRAMES_FD, pixels, slot * SLOT_LEN)
        send({"type": "frame", "slot": slot, "width": size[0], "height": size[1]})
        slot = 1 - slot
        dirty = shown = False
log({"type": "stopped"})
