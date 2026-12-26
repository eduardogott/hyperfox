#!/usr/bin/env python3
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at http://mozilla.org/MPL/2.0/.

"""Prints the notices of the crates linked into the native host and plugins."""

import json
import os
import pathlib
import subprocess
import sys

WORKSPACE = pathlib.Path(__file__).resolve().parent.parent
NOTICE_NAMES = ("licen", "copying", "notice", "copyright", "unlicense")


def linked_packages():
    """Yields the crates that the binaries depend on."""
    target = os.environ.get("CARGO_BUILD_TARGET") or next(
        line.split()[1]
        for line in subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
        if line.startswith("host:")
    )
    metadata = json.loads(
        subprocess.check_output(
            ["cargo", "metadata", "--format-version=1", "--locked"]
            + ["--filter-platform", target],
            cwd=WORKSPACE,
        )
    )
    dependencies = {
        node["id"]: [
            dep["pkg"]
            for dep in node["deps"]
            if any(kind["kind"] is None for kind in dep["dep_kinds"])
        ]
        for node in metadata["resolve"]["nodes"]
    }
    linked = set()
    pending = list(metadata["workspace_members"])
    while pending:
        package = pending.pop()
        if package not in linked:
            linked.add(package)
            pending.extend(dependencies[package])
    for package in sorted(metadata["packages"], key=lambda p: (p["name"], p["version"])):
        if package["id"] in linked and package["source"]:
            yield package


def main():
    print("The native host and plugins contain code from the projects below.")
    for package in linked_packages():
        print(f"\n{'=' * 78}\n{package['name']} {package['version']}")
        print(f"License: {package['license'] or 'see below'}")
        print(package["repository"] or "")
        root = pathlib.Path(package["manifest_path"]).parent
        notices = [
            path
            for path in sorted(root.iterdir())
            if path.is_file() and path.name.lower().startswith(NOTICE_NAMES)
        ]
        if not notices:
            print(f"warning: {package['name']} has no notice file", file=sys.stderr)
        for path in notices:
            print(f"\n--- {path.name}\n")
            print(path.read_text(encoding="utf-8", errors="replace").strip())


if __name__ == "__main__":
    main()
