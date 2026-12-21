#!/usr/bin/env python3
"""Check engine mutant points: sites, registry, `with` callers and release binaries.

    python3 tools/static/mutant_points.py [--root DIR] [--release-binary PATH]

Engine points (docs/hld/16-scenarios.md, "Engine points") are `mutant::on("name")` calls
in gx-state, gx-view and gx-core, named in a `POINTS` table under
crates/gx-scenario/src/run/engine/mutant/. The check fails when:
  - a site's argument is not a string literal matching [a-z0-9]+(-[a-z0-9]+)*;
  - the site names and the registered names differ, or either side repeats a name;
  - `mutant::with(` is called outside crates/gx-state/ and the scenario engine
    (crates/gx-scenario/src/run/engine.rs and crates/gx-scenario/src/run/engine/);
  - a site name stands anywhere in the text, comments included, of a source a release crate
    embeds (the files its build.rs hands to tools/gen/sources.py, read from that build.rs):
    the text is in the release binary, and only the bench runs scan the binary (#4706: the pins
    workflow's shard 1 three times a day, and the gate's bench group on a hand run with bench=true);
  - with --release-binary, a site name occurs in the binary (a missing file is a SKIP).
Comments are ignored for the site scan itself. A tools/gate.sh step (hard); exit 1 on any failure.
"""
import argparse
import re
import sys
from pathlib import Path

SITE_DIRS = ("crates/gx-state/src", "crates/gx-view/src", "crates/gx-core/src")
REGISTRY_DIR = "crates/gx-scenario/src/run/engine/mutant"
SITE_SKIP = "crates/gx-state/src/mutant.rs"
WITH_OK = ("crates/gx-state/", "crates/gx-scenario/src/run/engine/", "crates/gx-scenario/src/run/engine.rs")
NAME = re.compile(r"[a-z0-9]+(-[a-z0-9]+)*")
LEX = re.compile(r'"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])\'|//[^\n]*|/\*.*?\*/', re.S)
SITE = re.compile(r"\bmutant::on\s*\(\s*(\"(?:\\.|[^\"\\])*\")?")
WITH = re.compile(r"\bmutant::with\s*\(")
ROW = re.compile(r'\(\s*M::\w+\s*,\s*"([^"]*)"\s*,?\s*\)')


def strip_comments(text):
    """Blank comments, keep strings and line numbers."""
    def f(m):
        t = m.group(0)
        return t if t[0] in "\"'" else re.sub(r"[^\n]", " ", t)
    return LEX.sub(f, text)


def rs_files(root, rel):
    base = Path(root) / rel
    if base.is_file():
        return [base]
    return sorted(base.rglob("*.rs")) if base.is_dir() else []


def line_of(text, pos):
    return text.count("\n", 0, pos) + 1


def sites(root):
    """Return (list of (name, file:line), list of error strings)."""
    found, errs = [], []
    for d in SITE_DIRS:
        for p in rs_files(root, d):
            rel = p.relative_to(root).as_posix()
            if rel == SITE_SKIP:
                continue
            text = strip_comments(p.read_text())
            for m in SITE.finditer(text):
                where = f"{rel}:{line_of(text, m.start())}"
                lit = m.group(1)
                if lit is None:
                    errs.append(f"{where}: mutant::on takes a string literal, not an expression")
                elif not NAME.fullmatch(lit[1:-1]):
                    errs.append(f"{where}: point name {lit} is not lower-case words joined by '-'")
                else:
                    found.append((lit[1:-1], where))
    return found, errs


def registered(root):
    """Return a list of (name, file:line) from every POINTS table."""
    out = []
    for p in rs_files(root, REGISTRY_DIR):
        raw = p.read_text()
        text = strip_comments(raw)
        for t in re.finditer(r"\bPOINTS\b[^=]*=\s*&\[(.*?)\];", text, re.S):
            for r in ROW.finditer(t.group(1)):
                pos = t.start(1) + r.start()
                out.append((r.group(1), f"{p.relative_to(root).as_posix()}:{line_of(text, pos)}"))
    return out


def with_callers(root):
    errs = []
    for p in rs_files(root, "crates"):
        rel = p.relative_to(root).as_posix()
        if any(rel.startswith(ok) for ok in WITH_OK):
            continue
        text = strip_comments(p.read_text())
        for m in WITH.finditer(text):
            errs.append(f"{rel}:{line_of(text, m.start())}: mutant::with outside gx-state and the scenario engine")
    return errs


GENERATE = re.compile(r"\bgenerate_sources\s*\(")
STR = re.compile(r'"((?:\\.|[^"\\])*)"')
FLAGS = ("--scan", "--also", "--exclude")


def embedded(root):
    """Return a list of (crate-relative path, repo-relative path) of the files each
    `generate_sources` build.rs under crates/ embeds, from the build.rs's own arguments."""
    out = []
    for b in sorted(Path(root).glob("crates/*/build.rs")):
        m = GENERATE.search(b.read_text())
        if not m:
            continue
        call = strip_comments(b.read_text())[m.end():]
        end = call.find("&[", call.find("&[") + 2)  # the second array lists watched paths
        lits = [x.group(1) for x in STR.finditer(call[:end] if end > 0 else call)]
        scans, also, excl = [], [], []
        for flag, val in zip(lits, lits[1:]):
            {"--scan": scans, "--also": also, "--exclude": excl}.get(flag, []).append(val)
        crate = b.parent
        found = set(also)
        for d in scans:
            found.update(p.relative_to(crate).as_posix() for p in (crate / d).rglob("*.rs"))
        for rel in sorted(found):
            if any(rel == e or rel.startswith(e.rstrip("/") + "/") for e in excl):
                continue
            if (crate / rel).is_file():
                out.append(((crate / rel).relative_to(root).as_posix(), crate.name))
    return out


def embedded_names(root, names):
    """Errors for a point name standing anywhere in an embedded source, comments included."""
    errs = []
    for rel, crate in embedded(root):
        text = (Path(root) / rel).read_text()
        for n in names:
            i = text.find(n)
            if i >= 0:
                errs.append(
                    f"{rel}:{line_of(text, i)}: engine point name {n!r} in a source {crate} embeds, "
                    "so it reaches the release binary: take the name out of the comment"
                )
    return errs


def dupes(pairs, side):
    seen, errs = {}, []
    for name, where in pairs:
        if name in seen:
            errs.append(f"{where}: {side} name {name!r} repeats {seen[name]}")
        seen.setdefault(name, where)
    return errs


def check(root):
    found, errs = sites(root)
    reg = registered(root)
    errs += dupes(found, "site") + dupes(reg, "registered")
    site_names = {n for n, _ in found}
    reg_names = {n for n, _ in reg}
    errs += [f"{w}: site {n!r} is not in any POINTS table" for n, w in found if n not in reg_names]
    errs += [f"{w}: registered point {n!r} has no mutant::on site" for n, w in reg if n not in site_names]
    errs += with_callers(root)
    errs += embedded_names(root, sorted(site_names | reg_names))
    return errs, sorted(site_names)


def scan_binary(path, names):
    data = Path(path).read_bytes()
    return [f"{path}: release binary contains point name {n!r}" for n in names if n.encode() in data]


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=str(Path(__file__).resolve().parents[2]))
    ap.add_argument("--release-binary")
    a = ap.parse_args(argv)
    errs, names = check(a.root)
    skipped = False
    if a.release_binary:
        if Path(a.release_binary).is_file():
            errs += scan_binary(a.release_binary, names)
        else:
            skipped = True
            print(f"mutant-points: SKIP release scan, {a.release_binary} does not exist")
    for e in errs:
        print(f"mutant-points: {e}")
    tail = " (release scan skipped)" if skipped else ""
    if errs:
        print(f"mutant-points: FAIL (hard) {len(errs)} problem(s), {len(names)} point(s)")
        return 1
    print(f"mutant-points: ok (hard) {len(names)} point(s){tail}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
