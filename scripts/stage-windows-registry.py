# SPDX-License-Identifier: GPL-3.0-or-later
"""Stage locked registry rows and only the crates fetched by the seed build."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import tomllib


def index_path(name):
    if len(name) < 3:
        return Path(str(len(name)), name)
    if len(name) == 3:
        return Path("3", name[0], name)
    return Path(name[:2], name[2:4], name)


def stage(root, home):
    registry = home / "registry"
    index, = (registry / "index").glob("index.crates.io-*/.cache")
    with (root / "Cargo.lock").open("rb") as lock:
        packages = tomllib.load(lock)["package"]
    rows = {}
    crates = {}
    for package in packages:
        if "source" not in package:
            continue
        name, version, digest = (package[key] for key in ("name", "version", "checksum"))
        if (package["source"] != "registry+https://github.com/rust-lang/crates.io-index"
                or not re.fullmatch(r"[a-z0-9_-]+", name)
                or not re.fullmatch(r"[a-zA-Z0-9.+-]+", version)
                or not re.fullmatch(r"[a-f0-9]{64}", digest)):
            raise ValueError(f"Unsupported lock entry: {name} {version}")
        relative = index_path(name)
        # Cargo's pinned sparse-cache format stores NUL-delimited JSON rows.
        candidates = ((row, json.loads(row)) for row in (index / relative).read_bytes().split(bytes([0]))
                      if row.startswith(b"{"))
        entry, = (row for row, data in candidates if data["name"] == name and data["vers"] == version
                  and data["cksum"] == digest)
        rows.setdefault(relative, []).append(entry)
        crates[f"{name}-{version}.crate"] = digest
    downloaded = sorted((registry / "cache" / index.parent.name).glob("*.crate"))
    inventory = root / "packaging/windows/source-notices/payloads.txt"
    expected = inventory.read_text(encoding="ascii").splitlines()
    if not expected or expected != sorted(set(expected)):
        raise ValueError("Expected a nonempty sorted source payload inventory without duplicates")
    actual = {path.name for path in downloaded}
    if actual != set(expected):
        raise ValueError(f"Windows source payload inventory changed; missing={sorted(set(expected) - actual)}, "
                         f"extra={sorted(actual - set(expected))}")
    dest = root / "registry"
    dest.mkdir()
    for relative, entries in rows.items():
        path = dest / "index" / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(bytes([10]).join(entries) + bytes([10]))
    payloads = []
    for path in downloaded:
        digest = hashlib.sha256(path.read_bytes()).hexdigest()
        if digest != crates.get(path.name):
            raise ValueError(f"Unexpected or modified crate payload: {path.name}")
        shutil.copyfile(path, dest / path.name)
        payloads.append({"file": path.name, "sha256": digest})
    (root / "source-registry.json").write_text(json.dumps({
        "index_origin": "https://index.crates.io/", "locked_rows": len(crates), "payloads": payloads,
    }, indent=2) + chr(10), encoding="utf-8")
    print(f"Staged {len(payloads)} original crate payloads and {len(crates)} locked index rows")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("seed_cargo_home", type=Path)
    args = parser.parse_args()
    try:
        stage(args.root, args.seed_cargo_home)
    except (OSError, ValueError, KeyError) as error:
        parser.exit(1, f"Windows registry staging failed: {error}" + chr(10))


if __name__ == "__main__":
    main()
