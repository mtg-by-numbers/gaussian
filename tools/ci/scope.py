"""Which workspace crates a diff touches (`own`) and affects (`affected`).

    python3 tools/ci/scope.py --since REF [--json]
    python3 tools/ci/scope.py --since REF --bazel-tests own|affected|checked

`own` is every crate the changed paths fall in or feed; `affected` adds every crate that depends on
one of those, through any dependency kind, transitively (from `cargo metadata --offline`, never a
hand list); `checked`, what a pull request tests, is `affected` without the crates that only play the
engine (`PLAYERS`), unless the diff touches them. A change to a global input (the workspace manifest, the toolchain pin, the build rules,
the generators, the allocator's sign-offs) makes `own` and `affected` every crate.

The inputs a crate reads from outside its own directory are derived, not listed: the `//...` labels
of its BUILD.bazel (resolved through the filegroup that holds them), the paths of the `build.rs`
that leave the crate, and the `include!` family paths that leave the crate (and the path strings of
a file a build script includes). `outside_items` lists each with its status, and a test fails when
one is neither global nor mapped, so a new outside input cannot be missed silently.

Paths that touch no crate (docs prose, other tools, ops, workflows) count as `other`.
"""
import argparse
import fnmatch
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
import paths  # noqa: E402

# Inputs every crate depends on. A prefix ending in `/` is a directory.
GLOBAL = (
    "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/",
    "MODULE.bazel", "MODULE.bazel.lock", "BUILD.bazel", ".bazelrc", ".bazelversion",
    "tools/build/", "tools/gen/", "alloc/", "tools/cards/", "tools/toolchain.toml", "clippy.toml",
)
# Crates that play the engine and that no engine crate needs. A pull request that changes only what is
# below them leaves their tests to main's 2-hourly run (`checked`).
PLAYERS = ("gx-client", "gx-infer", "gx-policy", "gx-run", "gx-search", "gx-server", "gx-train", "gx-web")
WILD = re.compile(r"[*?\[]")


# ---- path patterns -------------------------------------------------------------------------

def glob_match(pat, path):
    """`pat` against `path`, segment by segment: `*`, `?` and `[..]` inside a segment, `**` for any
    number of segments (zero too)."""
    def go(p, s):
        if not p:
            return not s
        if p[0] == "**":
            return any(go(p[1:], s[i:]) for i in range(len(s) + 1))
        return bool(s) and fnmatch.fnmatchcase(s[0], p[0]) and go(p[1:], s[1:])
    return go(pat.split("/"), path.split("/"))


def pat_hit(pat, path):
    """A scope pattern: `dir/` is a prefix, a pattern with wildcards is a glob, anything else a file."""
    if pat.endswith("/"):
        return path.startswith(pat)
    if WILD.search(pat):
        return glob_match(pat, path)
    return path == pat


def is_global(path):
    return any(pat_hit(g, path) for g in GLOBAL)


def pattern_global(pat):
    """Is every path `pat` can match a global input? Wildcards are cut back to their directory."""
    if not WILD.search(pat):
        return is_global(pat)
    lit = []
    for seg in pat.split("/"):
        if WILD.search(seg):
            break
        lit.append(seg)
    return bool(lit) and is_global("/".join(lit) + "/")


# ---- the workspace graph -------------------------------------------------------------------

def crate_dirs(meta, root=ROOT):
    """{crate name: workspace-relative directory, no trailing slash} of the path crates in `meta`."""
    out = {}
    for p in meta["packages"]:
        if p["source"] is None:
            out[p["name"]] = os.path.relpath(os.path.dirname(p["manifest_path"]), root).replace(os.sep, "/")
    return out


def rdeps(meta):
    """{crate: set of workspace crates that depend on it, transitively, any dependency kind}."""
    ws = {p["id"]: p["name"] for p in meta["packages"] if p["source"] is None}
    direct = {n: set() for n in ws.values()}
    for node in meta["resolve"]["nodes"]:
        if node["id"] not in ws:
            continue
        for d in node["deps"]:
            if d["pkg"] in ws:
                direct[ws[d["pkg"]]].add(ws[node["id"]])
    out = {}
    for n in direct:
        seen, todo = set(), list(direct[n])
        while todo:
            x = todo.pop()
            if x not in seen:
                seen.add(x)
                todo += direct[x]
        seen.discard(n)
        out[n] = seen
    return out


# ---- reading BUILD.bazel -------------------------------------------------------------------

def strip_comments(text):
    out, quote, i = [], None, 0
    while i < len(text):
        c = text[i]
        if quote:
            out.append(c)
            if c == "\\":
                out.append(text[i + 1:i + 2])
                i += 1
            elif c == quote:
                quote = None
        elif c in "\"'":
            quote = c
            out.append(c)
        elif c == "#":
            while i < len(text) and text[i] != "\n":
                i += 1
            continue
        else:
            out.append(c)
        i += 1
    return "".join(out)


def top_calls(text):
    """Top-level `name(...)` calls of a BUILD file, as strings."""
    text = strip_comments(text)
    calls, depth, start, quote = [], 0, None, None
    for i, c in enumerate(text):
        if quote:
            if c == quote and text[i - 1] != "\\":
                quote = None
        elif c in "\"'":
            quote = c
        elif c in "([{":
            if depth == 0 and c == "(":
                m = re.search(r"[A-Za-z_][\w.]*\s*$", text[:i])
                start = m.start() if m else i
            depth += 1
        elif c in ")]}":
            depth -= 1
            if depth == 0 and c == ")" and start is not None:
                calls.append(text[start:i + 1])
                start = None
    return calls


def arg_expr(call, key):
    """The text of the `key = <expr>` argument of a call, up to the comma that ends it."""
    m = re.search(r"\b%s\s*=\s*" % re.escape(key), call)
    if not m:
        return ""
    depth, quote, i = 0, None, m.end()
    for j in range(m.end(), len(call)):
        c = call[j]
        if quote:
            if c == quote and call[j - 1] != "\\":
                quote = None
        elif c in "\"'":
            quote = c
        elif c in "([{":
            depth += 1
        elif c in ")]}":
            if depth == 0:
                return call[i:j]
            depth -= 1
        elif c == "," and depth == 0:
            return call[i:j]
    return call[i:]


def split_label(label):
    body = label[2:]
    if ":" in body:
        pkg, _, name = body.partition(":")
    else:
        pkg, name = body, os.path.basename(body)
    return pkg, name


def resolve_label(root, label, pkg_here="", depth=0):
    """Workspace path patterns a `//pkg:name` (or `:name`) label stands for, or None if unknown."""
    if depth > 6:
        return None
    if label.startswith(":"):
        pkg, name = pkg_here, label[1:]
    else:
        pkg, name = split_label(label)
    build = None
    for b in ("BUILD.bazel", "BUILD"):
        if os.path.isfile(os.path.join(root, pkg, b)):
            build = os.path.join(root, pkg, b)
            break
    pats = []
    if build:
        with open(build, encoding="utf-8", errors="replace") as fh:
            calls = top_calls(fh.read())
        for call in calls:
            if re.search(r"\bname\s*=\s*\"%s\"" % re.escape(name), call):
                for s in re.findall(r"\"([^\"]*)\"", arg_expr(call, "srcs")):
                    if s.startswith(":") or s.startswith("//"):
                        sub = resolve_label(root, s, pkg, depth + 1)
                        if sub is None:
                            return None
                        pats += sub
                    else:
                        pats.append(os.path.normpath(os.path.join(pkg, s)).replace(os.sep, "/"))
                if pats:
                    return pats
    p = os.path.join(pkg, name).replace(os.sep, "/").lstrip("/")
    if os.path.exists(os.path.join(root, p)):
        return [p + "/" if os.path.isdir(os.path.join(root, p)) else p]
    return None


# ---- the inputs a crate reads from outside its directory -----------------------------------

def _read(path):
    with open(path, encoding="utf-8", errors="replace") as fh:
        return fh.read()


def _item(crate, source, item, pats):
    if pats is None:
        status, pats = "unresolved", []
    elif all(pattern_global(p) for p in pats):
        status = "global"
    else:
        status = "mapped"
    return {"crate": crate, "source": source, "item": item, "status": status, "patterns": pats}


def _as_path(root, rel):
    rel = os.path.normpath(rel).replace(os.sep, "/")
    return rel + "/" if os.path.isdir(os.path.join(root, rel)) else rel


def outside_items(root, crates):
    """Every outside input found in each crate's BUILD.bazel, build.rs and includes.

    `crates` is {name: dir}. Each item: crate, source, item (the label or path as written), status
    (`global`, `mapped` or `unresolved`) and the workspace path patterns it stands for."""
    items = []
    for name, d in sorted(crates.items()):
        cdir = os.path.join(root, d)
        labels = []
        b = os.path.join(cdir, "BUILD.bazel")
        if os.path.isfile(b):
            text = strip_comments(_read(b))
            labels = re.findall(r"\"(//[^\"]*)\"", text)
            gen = os.path.join(root, "tools", "gen", "gen.bzl")
            if re.search(r"\bgx_gen\(", text) and os.path.isfile(gen):
                labels += re.findall(r"\"(//[^\"]*)\"", strip_comments(_read(gen)))
        for lab in dict.fromkeys(labels):
            if lab.startswith("//crates/") or lab.startswith("//visibility:"):
                continue
            items.append(_item(name, "BUILD.bazel", lab, resolve_label(root, lab)))
        seen = set()
        found = [(f, t) for f, t in paths.escaping_includes(root, [d + "/"])]
        brs = os.path.join(cdir, "build.rs")
        if os.path.isfile(brs):
            for lit in re.findall(r"\"((?:\.\./)+[^\"]*)\"", _read(brs)):
                tgt = os.path.normpath(os.path.join(d, lit)).replace(os.sep, "/")
                if not (tgt + "/").startswith(d + "/"):
                    found.append((os.path.join(d, "build.rs"), tgt))
        for src, tgt in found:
            if (src, tgt) in seen:
                continue
            seen.add((src, tgt))
            items.append(_item(name, "build.rs" if src.endswith("build.rs") else "include", tgt,
                               [_as_path(root, tgt)]))
            full = os.path.join(root, tgt)
            if src.endswith("build.rs") and tgt.endswith(".rs") and os.path.isfile(full):
                for lit in dict.fromkeys(re.findall(r"\.join\(\"([^\"]+)\"\)", _read(full))):
                    if ".." not in lit and os.path.exists(os.path.join(root, lit)):
                        items.append(_item(name, "build.rs-included", lit, [_as_path(root, lit)]))
    return items


def outside_map(items):
    """[(pattern, crate)] of the mapped items, sorted."""
    return sorted({(p, i["crate"]) for i in items if i["status"] == "mapped" for p in i["patterns"]})


# ---- the model and the answers -------------------------------------------------------------

def build(meta, root=ROOT):
    crates = crate_dirs(meta, root)
    items = outside_items(root, crates)
    return {"crates": crates, "rdeps": rdeps(meta), "outside": outside_map(items), "items": items}


def own(files, model):
    """Sorted names of the crates the changed `files` touch or feed."""
    if any(is_global(f) for f in files):
        return sorted(model["crates"])
    out = set()
    for f in files:
        for name, d in model["crates"].items():
            if f.startswith(d + "/"):
                out.add(name)
        for pat, name in model["outside"]:
            if pat_hit(pat, f):
                out.add(name)
    return sorted(out)


def affected(files, model):
    """`own` plus every workspace crate that depends on one of them, transitively."""
    base = own(files, model)
    out = set(base)
    for n in base:
        out |= model["rdeps"].get(n, set())
    return sorted(out)


def checked(files, model):
    """What a pull request tests: `affected` without the `PLAYERS` that the diff itself does not touch.
    Every crate, when it changes a global input."""
    base = own(files, model)
    return [n for n in affected(files, model) if n in base or n not in PLAYERS]


def classify(files, model):
    """{"own", "affected", "global", "other"}: `other` counts the files that touch no crate."""
    glob = any(is_global(f) for f in files)
    o = own(files, model)
    other = 0
    if not glob:
        for f in files:
            if not own([f], model):
                other += 1
    return {"own": o, "affected": affected(files, model), "checked": checked(files, model),
            "global": glob, "other": other}


def bazel_patterns(result, model, which):
    """One `//dir/...` per crate, `//...` when global, nothing when no crate is touched."""
    if result["global"]:
        return ["//..."]
    return ["//%s/..." % model["crates"][n] for n in result[which]]


# ---- the command line ----------------------------------------------------------------------

def diff_files(ref, root=ROOT):
    """Files changed between `ref` and HEAD, or None when git cannot say."""
    p = subprocess.run(["git", "diff", "--name-only", "--no-renames", ref, "HEAD"], cwd=root,
                       capture_output=True, text=True)
    if p.returncode != 0:
        return None
    return [ln for ln in p.stdout.splitlines() if ln]


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--since", required=True, help="diff base: files from `git diff --name-only REF HEAD`")
    ap.add_argument("--json", action="store_true", help="print the classification as JSON")
    ap.add_argument("--bazel-tests", choices=("own", "affected", "checked"),
                    help="print one Bazel pattern per line instead")
    ap.add_argument("--root", default=ROOT, help=argparse.SUPPRESS)
    a = ap.parse_args(argv)
    meta = paths.load_meta(a.root)
    model = build(meta, a.root)
    files = diff_files(a.since, a.root)
    if files is None:
        print(f"scope: cannot read the diff since {a.since}; treating it as global", file=sys.stderr)
        every = sorted(model["crates"])
        res = {"own": every, "affected": every, "checked": every, "global": True, "other": 0}
    else:
        res = classify(files, model)
    if a.bazel_tests:
        for ln in bazel_patterns(res, model, a.bazel_tests):
            print(ln)
    elif a.json:
        print(json.dumps(dict(res, files=len(files) if files is not None else None), indent=1, sort_keys=True))
    else:
        print(f"scope: {len(res['own'])} own, {len(res['affected'])} affected, "
              f"global={str(res['global']).lower()}, other={res['other']}")
        print("own: " + " ".join(res["own"]))
        print("affected: " + " ".join(res["affected"]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
