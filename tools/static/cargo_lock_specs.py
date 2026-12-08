#!/usr/bin/env python3
"""Refuse a MODULE.bazel `crate.spec` that Cargo.lock does not satisfy (#3293).

    python3 tools/static/cargo_lock_specs.py [--root DIR]

`crate.spec(package = "x", version = "V")` in MODULE.bazel names a crate that
crate_universe resolves beside the `from_cargo` lockfile. When a spec names a
package (or a version) that Cargo.lock lacks, Bazel fails to resolve and main
goes red while Cargo stays green: #3208 left main red 8.9 h. A spec is met when
Cargo.lock holds a package of that name whose version satisfies the spec's
version (a Cargo requirement: caret by default, `=`, `^`, `~` and a bare
version read; build metadata after `+` is ignored). Exit 1 on any miss.

Tests: tools/static/test_cargo_lock_specs.py.
"""
import argparse
import re
import sys
from pathlib import Path

SPEC = re.compile(r"crate\.spec\(([^()]*)\)", re.S)
ARG = re.compile(r'(\w+)\s*=\s*"([^"]*)"')
PKG = re.compile(r'^name = "([^"]+)"\nversion = "([^"]+)"', re.M)


def specs(text):
    """Each crate.spec call as (package, version or None)."""
    out = []
    for body in SPEC.findall(text):
        args = dict(ARG.findall(body))
        out.append((args.get("package"), args.get("version")))
    return out


def lock_packages(text):
    """Cargo.lock as {name: [version, ...]}."""
    found = {}
    for name, version in PKG.findall(text):
        found.setdefault(name, []).append(version)
    return found


def nums(version):
    core = version.split("+")[0].split("-")[0]
    return [int(p) for p in core.split(".") if p.isdigit()]


def satisfies(have, req):
    """Does `have` meet Cargo requirement `req`? Comparators are not supported."""
    req = req.strip()
    op = "^"
    if req[:1] in "=^~":
        op, req = req[0], req[1:].strip()
    want, got = nums(req), nums(have)
    if not want or len(got) < 3:
        return False
    want = want + [0] * (3 - len(want))
    given = len(nums(req))
    if op == "=":
        return got[:3] == want[:3] if given == 3 else got[:given] == want[:given]
    if got[:3] < want[:3]:
        return False
    if op == "~":
        keep = 1 if given == 1 else 2
        return got[:keep] == want[:keep]
    # caret: the leftmost non-zero component is fixed
    for i in range(3):
        if want[i] != 0 or i == 2 or i == given - 1:
            return got[: i + 1] == want[: i + 1]
    return True


def check(root):
    module = (root / "MODULE.bazel").read_text()
    lock = lock_packages((root / "Cargo.lock").read_text())
    bad = []
    for package, version in specs(module):
        if package is None:
            bad.append("a crate.spec names no package")
        elif package not in lock:
            bad.append(f"crate.spec {package} {version or '*'}: no such package in Cargo.lock")
        elif version and not any(satisfies(v, version) for v in lock[package]):
            bad.append(
                f"crate.spec {package} {version}: Cargo.lock holds {', '.join(lock[package])}"
            )
    return bad


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=str(Path(__file__).resolve().parents[2]))
    root = Path(ap.parse_args(argv).root)
    bad = check(root)
    for line in bad:
        print(f"cargo-lock-specs: {line}")
    if bad:
        print("cargo-lock-specs: FAIL (MODULE.bazel names what Cargo.lock lacks; run cargo update -p <name>)")
        return 1
    print("cargo-lock-specs: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
