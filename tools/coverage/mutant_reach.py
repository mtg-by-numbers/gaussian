#!/usr/bin/env python3
"""Mutant reach census: which wrong engines can a real-card scenario kill.

    python3 tools/coverage/mutant_reach.py [--root DIR] [--write | --check]

Every mutation acts on a scenario's `Game`, so all of them reach DSL cards. A
mutation reaches real cards (an `oracle` def, `run/engine/oracle/`) unless its
only use sites are in the DSL card-table builder (`run/engine/program.rs` and
`run/engine/program/`, except `program/face.rs`, the face build both programs
share). An engine point (a `POINTS` row: `mutant::on` in gx-state, gx-view or
gx-core) acts below the card table, so it reaches both. Sites are found by name
(`M::V`, `Mutation::V`) outside the group's `ALL`/`SCOPED`/`POINTS`/`HOMES`
tables. A variant with no site is `unused`.

The tracked census is `docs/reports/mutant-reach.tsv`: one row per group
(one line per group file, each mutant listed under real, dsl-only or unused;
every mutant reaches DSL cards), then `#summary` and `#dsl-only-rules`: the
rule ids whose every killer is DSL-only. `--write`
regenerates it; `--check` fails when it is stale. Measured at main 86bb5ea73.
"""
import argparse
import re
import sys
from pathlib import Path

ENG = "crates/gx-scenario/src/run/engine"
OUT = "docs/reports/mutant-reach.tsv"
GROUP = re.compile(r"\bgroup!\s*\{\s*(\w+)\s*;(.*?)\n\}", re.S)
VARIANT = re.compile(r"^\s{4}(\w+),\s*$", re.M)
ROW = re.compile(r"^\s*\(\s*M::(\w+)\s*,", re.M)
ALLTAB = re.compile(r"pub const (ALL|SCOPED)\b[^=]*=\s*&\[(.*?)\];", re.S)
TABLES = re.compile(r"pub const (?:ALL|SCOPED|POINTS|HOMES)\b[^=]*=\s*&\[.*?\];", re.S)
COMMENT = re.compile(r"//[^\n]*")
POINTS = re.compile(r"pub const POINTS\b[^=]*=\s*&\[(.*?)\];", re.S)
IDS = re.compile(r'"([0-9]{3}(?:\.[0-9a-z]+)*)"')


def is_dsl_site(rel):
    return rel == f"{ENG}/program.rs" or (
        rel.startswith(f"{ENG}/program/") and rel != f"{ENG}/program/face.rs")


def census(root):
    root = Path(root)
    files = {}
    for p in sorted((root / ENG).rglob("*.rs")):
        files[p.relative_to(root).as_posix()] = COMMENT.sub("", p.read_text())
    groups = []
    for rel, text in files.items():
        if not rel.startswith(f"{ENG}/mutant/"):
            continue
        m = GROUP.search(text)
        if not m:
            continue
        body = re.sub(r"///[^\n]*", "", m.group(2))
        raw = (root / rel).read_text()
        body = re.sub(r"///[^\n]*", "", GROUP.search(raw).group(2))
        variants = VARIANT.findall(body)
        ids = {}
        for t in ALLTAB.finditer(text):
            for row in re.split(r"\n    \(", "\n" + t.group(2)):
                r = re.match(r"\s*M::(\w+)", row)
                if r:
                    ids.setdefault(r.group(1), set()).update(IDS.findall(row))
        points = set()
        for t in POINTS.finditer(text):
            points.update(re.findall(r"\(\s*M::(\w+)\s*,", t.group(1)))
        # Text with the table rows blanked: what is left are use sites.
        groups.append((rel, m.group(1), variants, ids, points))
    use = re.compile(r"\b[A-Za-z_][A-Za-z0-9_]*::([A-Z]\w*)\b")
    dsl_n, real_n = {}, {}
    own = {rel: TABLES.sub("", files[rel]) for rel, *_ in groups}
    for frel, text in files.items():
        tab = dsl_n if is_dsl_site(frel) else real_n
        for name in use.findall(text):
            tab[name] = tab.get(name, 0) + 1
    # A group file's own table rows name each variant once per row; take them off.
    for rel, var, variants, ids, points in groups:
        for name in use.findall(files[rel]):
            real_n[name] = real_n.get(name, 0) - 1
        for name in use.findall(own[rel]):
            real_n[name] = real_n.get(name, 0) + 1
    rows = []
    for rel, var, variants, ids, points in groups:
        for v in variants:
            if v in points or real_n.get(v, 0) > 0:
                kind = "real"
            elif dsl_n.get(v, 0) > 0:
                kind = "dsl-only"
            else:
                kind = "unused"
            rows.append((Path(rel).stem, v, kind, sorted(ids.get(v, ()))))
    return rows


def render(rows):
    """One line per group listing each mutant by reach, then the summary and the rules."""
    out = ["# group\treal (reaches DSL and real cards)\tdsl-only\tunused (no use site found)"]
    by = {}
    for g, v, kind, ids in rows:
        by.setdefault(g, {"real": [], "dsl-only": [], "unused": []})[kind].append(v)
    for g, k in by.items():
        out.append("\t".join([g] + [",".join(k[c]) for c in ("real", "dsl-only", "unused")]))
    killers = {}
    for g, v, kind, ids in rows:
        for i in ids:
            killers.setdefault(i, []).append(kind)
    only = sorted(i for i, ks in killers.items() if all(k == "dsl-only" for k in ks))
    n = {k: sum(1 for r in rows if r[2] == k) for k in ("real", "dsl-only", "unused")}
    out.append(f"#summary\tmutants={len(rows)}\treal={n['real']}\tdsl-only={n['dsl-only']}\tunused={n['unused']}")
    out.append("#dsl-only-rules\t" + ",".join(only))
    return "\n".join(out) + "\n"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=".")
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--check", action="store_true")
    a = ap.parse_args()
    text = render(census(a.root))
    path = Path(a.root) / OUT
    if a.write:
        path.write_text(text)
        print(f"mutant-reach: wrote {OUT}")
    elif a.check:
        if not path.exists() or path.read_text() != text:
            print(f"mutant-reach: {OUT} is stale; run tools/coverage/mutant_reach.py --write")
            return 1
        print("mutant-reach: ok")
    else:
        sys.stdout.write(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
