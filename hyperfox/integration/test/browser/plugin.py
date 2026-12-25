#!/usr/bin/env python3
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at http://mozilla.org/MPL/2.0/.

"""Plugin without an interface that the browser tests control by address."""

import json
import os
import struct
import sys


def read():
    header = sys.stdin.buffer.read(4)
    if len(header) < 4:
        return None
    return json.loads(sys.stdin.buffer.read(struct.unpack("<I", header)[0]))


def send(message):
    body = json.dumps(message).encode()
    sys.stdout.buffer.write(struct.pack("<I", len(body)) + body)
    sys.stdout.buffer.flush()


def handle(url):
    with open(os.path.join(init["dataDir"], "urls"), "a") as log:
        log.write(url + "\n")
    if url.endswith("?crash"):
        os.abort()
    if url.endswith("?open-original"):
        send({"type": "openInBrowser", "url": url})


init = read()
if init["url"].endswith("?fail-to-start"):
    sys.exit(1)
send({"type": "ready"})
handle(init["url"])
while (message := read()) and message["type"] == "openUrl":
    handle(message["url"])
