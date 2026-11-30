"""Which changed paths can move a benchmarked count (tools/bench/regress.py --changed-since).

The paths are the crates `gx-bench` builds (its transitive dependencies in the cargo graph, from
`cargo metadata`, not a hand list) plus the few inputs that sit outside a crate directory: the
workspace manifest and lock, the toolchain pin, the build-script generator, the allocator's
sign-off file, the card-data pin, the bench tools and baseline, and the gate itself. A diff that
touches none of them (docs, web, ops, markdown, other workflows) cannot change a count.
"""
import json
import os
import re
import subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
TARGET = "gx-bench"
# Inputs outside the crates' own directories. A prefix ending in `/` is a directory.
EXTRA = (
    "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/",
    "tools/gen/", "alloc/", "tools/cards/", "tools/bench/", "docs/hld/spec/bench-baseline.json",
    "tools/gate.sh", ".github/workflows/gate.yml", ".github/workflows/bench-main.yml",
)
INCLUDE = re.compile(r'include(?:_str|_bytes)?!\(\s*(?:concat!\([^)]*\)|"([^"]+)")')


def closure(meta, target=TARGET):
    """Names of `target` and everything it depends on, from `cargo metadata` JSON (any dependency kind)."""
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    names = {p["id"]: p["name"] for p in meta["packages"]}
    start = [i for i, n in names.items() if n == target]
    if not start:
        raise ValueError(f"{target} is not in the cargo graph")
    seen, todo = set(), list(start)
    while todo:
        i = todo.pop()
        if i not in seen:
            seen.add(i)
            todo += [d["pkg"] for d in nodes[i]["deps"]]
    return seen


def crate_dirs(meta, root=ROOT, target=TARGET):
    """Workspace-relative directories (with a trailing `/`) of the path crates `target` builds."""
    pkgs = {p["id"]: p for p in meta["packages"]}
    out = []
    for i in sorted(closure(meta, target)):
        p = pkgs[i]
        if p["source"] is None:
            out.append(os.path.relpath(os.path.dirname(p["manifest_path"]), root).replace(os.sep, "/") + "/")
    return out


def load_meta(root=ROOT):
    p = subprocess.run(["cargo", "metadata", "--format-version", "1", "--offline"], cwd=root,
                       capture_output=True, text=True)
    if p.returncode != 0:
        raise RuntimeError(p.stderr.strip()[-300:] or "cargo metadata failed")
    return json.loads(p.stdout)


def benchmarked(prefixes):
    """A predicate: does a changed path fall under one of `prefixes`."""
    def hit(path):
        return any(path == q or (q.endswith("/") and path.startswith(q)) for q in prefixes)
    return hit


def prefixes(meta, root=ROOT):
    return list(EXTRA) + crate_dirs(meta, root)


def touched(files, prefs):
    """The changed files that can move a count."""
    hit = benchmarked(prefs)
    return [f for f in files if hit(f)]


def escaping_includes(root, dirs):
    """(file, resolved workspace path) of every include of a file outside its crate, in `dirs`.
    Only src/ and build.rs count: tests and benches are not in the measured binary."""
    out = []
    for d in dirs:
        for dp, _, fs in os.walk(os.path.join(root, d)):
            for f in fs:
                rel = os.path.relpath(os.path.join(dp, f), os.path.join(root, d))
                if f.endswith(".rs") and (rel.startswith("src" + os.sep) or rel == "build.rs"):
                    full = os.path.join(dp, f)
                    with open(full, encoding="utf-8", errors="replace") as fh:
                        text = fh.read()
                    for m in INCLUDE.finditer(text):
                        if m.group(1) and m.group(1).startswith("../"):
                            tgt = os.path.relpath(os.path.normpath(os.path.join(dp, m.group(1))), root)
                            if not tgt.startswith(d):
                                out.append((os.path.relpath(full, root), tgt))
    return out


def changed_files(ref, root=ROOT):
    """Files changed between `ref` and HEAD, or None when git cannot say (then nothing is skipped)."""
    p = subprocess.run(["git", "diff", "--name-only", ref, "HEAD"], cwd=root, capture_output=True, text=True)
    if p.returncode != 0:
        return None
    return [ln for ln in p.stdout.splitlines() if ln]


def skip_reason(files, prefs):
    """The SKIP line when no changed file can move a count, else None. `files` None: cannot tell."""
    if files is None or touched(files, prefs):
        return None
    return f"bench-regress: SKIP (no benchmarked path changed: {len(files)} files)"
