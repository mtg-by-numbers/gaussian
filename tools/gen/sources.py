#!/usr/bin/env python3
"""Generate a crate's `&[(name, text)]` source list from a directory scan.

  python3 tools/gen/sources.py --pkg crates/gx-compile --scan src --base src \
      --exclude src/lib.rs --out OUT.rs

Replaces the hand-edited COMPILE_SOURCES and LOWER_SOURCES lists: a lane that adds a
source file no longer edits a shared list. The output is one Rust expression, meant for
`include!(env!(..))` in a `pub const X: &[(&str, &str)] = ...;`:

- one entry per `*.rs` file under each `--scan` directory (relative to `--pkg`) and per
  `--also` file, minus every `--exclude` (a file, or a directory with its subtree);
- the name is the file's path relative to `--base` (so `../x.rs` for a file above it);
- entries are sorted by name in byte order, the order the digests sort to, so the
  hashed result is the same whatever order the files are listed in;
- the text is `include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/<path>"))`, which names
  the file the same way under Cargo and Bazel.
"""
import argparse, os, posixpath, sys


def scan(pkg, scans, also, excludes):
    """The sorted package-relative paths: every .rs under `scans`, plus `also`."""
    found = set(also)
    for d in scans:
        for dirpath, dirnames, files in os.walk(os.path.join(pkg, d)):
            dirnames.sort()
            for f in files:
                if f.endswith(".rs"):
                    rel = posixpath.relpath(os.path.join(dirpath, f).replace(os.sep, "/"), pkg)
                    found.add(rel)
    keep = []
    for rel in sorted(found):
        if any(rel == e or rel.startswith(e.rstrip("/") + "/") for e in excludes):
            continue
        if not os.path.isfile(os.path.join(pkg, rel)):
            sys.exit(f"sources.py: {rel} is not a file under {pkg}")
        keep.append(rel)
    return keep


def render(paths, base):
    rows = sorted((posixpath.relpath(p, base), p) for p in paths)
    lines = ["&["]
    for name, p in rows:
        lines.append(f'    ("{name}", include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/{p}"))),')
    lines.append("]")
    return "\n".join(lines) + "\n"


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--pkg", required=True, help="the crate directory (CARGO_MANIFEST_DIR)")
    ap.add_argument("--scan", action="append", default=[], help="directory of .rs files, under --pkg")
    ap.add_argument("--also", action="append", default=[], help="one more file, under --pkg")
    ap.add_argument("--exclude", action="append", default=[], help="file or directory, under --pkg")
    ap.add_argument("--base", required=True, help="names are relative to this, under --pkg")
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    paths = scan(a.pkg, a.scan, a.also, a.exclude)
    if not paths:
        sys.exit("sources.py: no files found")
    text = render(paths, a.base)
    os.makedirs(os.path.dirname(os.path.abspath(a.out)), exist_ok=True)
    with open(a.out, "w") as f:
        f.write(text)


if __name__ == "__main__":
    main()
