#!/usr/bin/env python3
"""Refuse a file under gx-front's lane directory that Bazel's `lanes_list` does not copy.

    python3 tools/static/lanes_flat.py [--root DIR]

`crates/gx-front/BUILD.bazel` feeds `gx_lanes` only `glob(["src/lower/lanes/*.rs"])`, so a
`#[path]` submodule in a subfolder (`lanes/<lane>/x.rs`) builds under Cargo and fails under
Bazel with `couldn't read .../lanes_list/<lane>/x.rs` (#5378, issue #5384). The directory
holds top-level `*.rs` lane files and `ORDER` only; inline a helper module in its lane file.

A tools/orch/preflight.sh step (`lanes-flat`). Exit 1 on any finding.
Tests: tools/static/test_lanes_flat.py.
"""
import argparse
import sys
from pathlib import Path

LANES = "crates/gx-front/src/lower/lanes"
RULE = "BUILD.bazel's lanes_list copies only glob(src/lower/lanes/*.rs): inline the module in its lane file"


def findings(root):
    base = Path(root, LANES)
    if not base.is_dir():
        return []
    out = []
    for p in sorted(base.rglob("*")):
        if p.is_file() and p.parent != base:
            out.append(f"{p.relative_to(root)}: lane file in a subfolder; {RULE}")
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=Path(__file__).resolve().parents[2])
    found = findings(ap.parse_args().root)
    for f in found:
        print(f)
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
