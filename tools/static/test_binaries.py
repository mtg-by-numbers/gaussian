#!/usr/bin/env python3
"""Refuse a test binary outside the one per crate that links its integration tests.

    python3 tools/static/test_binaries.py [--root DIR]

Linking one binary per `tests/*.rs` file linked each crate and its dependencies again
for every file: 1,421 Bazel test binaries and 1,367 Cargo ones on main at 7857ff276.
Each crate now links them into one Cargo binary and a few Bazel bundles
(tools/build/tests.bzl). This keeps it so:

* Bazel: no BUILD.bazel or .bzl file but tools/build/tests.bzl names `rust_test`
  (or `rust_test_suite`). A crate's tests/*.rs are `gx_tests`' targets; its own
  `#[cfg(test)]` tests are `gx_unit_test`'s.
* Cargo: a crate with a `tests/*.rs` file sets `autotests = false` and has one
  `[[test]]`, `name = "tests"`, `path = "tests/main.rs"`; no other `[[test]]` or
  `[[bench]]`, and no `benches/*.rs`. `tests/main.rs` names every other
  `tests/*.rs` once, in order, as `name = "name.rs",` in its `files!` list, so no
  file is left out of the binary. A crate with no tests has no `[[test]]`.

A tools/gate.sh step (`test-binaries`, hard; static group). Exit 1 on any finding.
Tests: tools/static/test_test_binaries.py.
"""
import argparse
import os
import re
import sys
import tomllib
from pathlib import Path

MACROS = "tools/build/tests.bzl"
RULE = re.compile(r"\brust_test(?:_suite)?\b")
ROOT_PATH = "tests/main.rs"
ENTRY = re.compile(r'^\s*(?:r#)?([A-Za-z_][A-Za-z0-9_]*)\s*=\s*"([^"]+)",\s*$')
SKIP_DIRS = {".git", ".worktrees", ".spike", "target", "node_modules", "fixtures", "bazel-out"}


def _code(line):
    """The line without its `#` comment (a `#` inside a string is rare enough in BUILD files)."""
    return line.split("#", 1)[0]


def _walk(root, names):
    for base, dirs, files in os.walk(root):
        dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS and not d.startswith((".", "bazel-")))
        for f in sorted(files):
            if f in names or f.endswith(".bzl"):
                yield Path(base, f).relative_to(root)


def bazel_findings(root):
    out = []
    for rel in _walk(root, {"BUILD.bazel", "BUILD"}):
        if rel.as_posix() == MACROS:
            continue
        for n, line in enumerate((root / rel).read_text(encoding="utf-8").splitlines(), 1):
            if RULE.search(_code(line)):
                out.append(f"{rel}:{n}: `rust_test` outside {MACROS}: integration tests are `gx_tests`, "
                           "a crate's own #[cfg(test)] tests `gx_unit_test`")
    return out


def _files_list(text):
    """The `files! { ... }` entries of a tests/main.rs, in order, as (ident, path)."""
    m = re.search(r"^files!\s*\{\n(.*?)^\}", text, re.S | re.M)
    if not m:
        return None
    entries = []
    for line in m.group(1).splitlines():
        if not line.strip() or line.strip().startswith("//"):
            continue
        e = ENTRY.match(line)
        entries.append((e.group(1), e.group(2)) if e else (None, line.strip()))
    return entries


def crate_findings(root, crate):
    rel = crate.relative_to(root)
    out = []
    manifest = tomllib.loads((crate / "Cargo.toml").read_text(encoding="utf-8"))
    package = manifest.get("package", {})
    tests = manifest.get("test", [])
    tests_dir = crate / "tests"
    files = sorted(p.stem for p in tests_dir.glob("*.rs") if p.name != "main.rs") if tests_dir.is_dir() else []
    for b in manifest.get("bench", []):
        out.append(f"{rel}/Cargo.toml: [[bench]] {b.get('name')!r} is a test binary of its own")
    for p in sorted((crate / "benches").glob("*.rs")) if (crate / "benches").is_dir() else []:
        out.append(f"{rel}/benches/{p.name}: a Cargo bench is a test binary of its own")
    if not files:
        for t in tests:
            out.append(f"{rel}/Cargo.toml: [[test]] {t.get('name')!r} but no tests/*.rs; drop it")
        if (crate / ROOT_PATH).exists():
            out.append(f"{rel}/{ROOT_PATH}: no tests/*.rs to link; drop it")
        return out
    if package.get("autotests") is not False:
        out.append(f"{rel}/Cargo.toml: set `autotests = false` in [package]: "
                   "Cargo makes every tests/*.rs a binary of its own")
    want = {"name": "tests", "path": ROOT_PATH}
    others = [t for t in tests if {k: t.get(k) for k in want} != want]
    if len(tests) - len(others) != 1:
        out.append(f'{rel}/Cargo.toml: want one [[test]] with name = "tests", path = "{ROOT_PATH}"')
    for t in others:
        out.append(f"{rel}/Cargo.toml: [[test]] {t.get('name')!r} ({t.get('path')}) is a test binary of its own; "
                   f"make it a module of {ROOT_PATH}")
    main = crate / ROOT_PATH
    if not main.exists():
        out.append(f"{rel}/{ROOT_PATH}: missing; it links every tests/*.rs into one binary")
        return out
    entries = _files_list(main.read_text(encoding="utf-8"))
    if entries is None:
        out.append(f"{rel}/{ROOT_PATH}: no `files! {{ ... }}` list")
        return out
    seen = []
    for ident, path in entries:
        if ident is None:
            out.append(f'{rel}/{ROOT_PATH}: want `name = "name.rs",`, got {path!r}')
        elif path != f"{ident}.rs":
            out.append(f'{rel}/{ROOT_PATH}: {ident} = "{path}": the module is named after its file')
        else:
            seen.append(ident)
    listed = set(seen)
    for name in files:
        if name not in listed:
            out.append(f'{rel}/{ROOT_PATH}: add `{name} = "{name}.rs",`: tests/{name}.rs is in no test binary')
    for name in sorted(listed - set(files)):
        out.append(f"{rel}/{ROOT_PATH}: {name} names no tests/{name}.rs")
    if len(seen) != len(listed):
        out.append(f"{rel}/{ROOT_PATH}: a file is listed twice")
    elif seen != sorted(seen):
        out.append(f"{rel}/{ROOT_PATH}: keep the files! list in order (two changes that add files then touch different lines)")
    return out


def findings(root):
    root = Path(root)
    out = bazel_findings(root)
    for manifest in sorted(root.glob("crates/*/Cargo.toml")):
        out += crate_findings(root, manifest.parent)
    return out


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--root", default=Path(__file__).resolve().parents[2])
    args = ap.parse_args(argv)
    out = findings(args.root)
    for line in out:
        print(f"test-binaries: {line}")
    if out:
        print(f"test-binaries: {len(out)} finding(s); see tools/static/test_binaries.py")
        return 1
    print("test-binaries: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
