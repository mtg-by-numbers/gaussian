#!/usr/bin/env python3
"""Merge the run.py outputs of the pins workflow's bench shards into one run.py document.

Each shard ran `tools/bench/run.py --only <its rows>`; `regress.py --refresh --from merged.json` takes the
union. The merge refuses what would make a baseline mixed: shards from different commits or backends, a row
measured twice, or (with --expect) a row of the old baseline that no shard measured.

  python3 tools/bench/merge.py OUT.json SHARD.json... [--expect BASELINE.json [--keep-missing [--missing-out FILE]]]
  python3 tools/bench/merge.py --same OLD.json NEW.json   # exit 0 when no count moved, 1 when one did

Results come back in the `--expect` baseline's order (rows it does not list follow, in shard order), the
`top` tables are unioned, and every other field is the first shard's, except `date`, which is the latest.

`--keep-missing` (with `--expect`): a row no shard measured (a part over its time limit) keeps its line from the
baseline, with `measured_at` set to the commit it was measured at (a row already kept keeps its older commit); the
last line names the missing rows, and `--missing-out` writes them as a note for the pull request body. At least one
shard must have measured a row: a run with no new part at all still fails.
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

SAME = ("commit", "backend", "schema")


def key(row):
    return f"{row['bench']}@{row['seats']}"


def merge(docs, expect=None):
    """One document from the shard documents `docs`; ValueError when they do not fit together."""
    if not docs:
        raise ValueError("no shard output to merge")
    first = docs[0]
    for i, d in enumerate(docs[1:], 2):
        for f in SAME:
            if d.get(f) != first.get(f):
                raise ValueError(f"shard {i} has {f} {d.get(f)!r}, shard 1 has {first.get(f)!r}")
    rows = {}
    for i, d in enumerate(docs, 1):
        for r in d.get("results", []):
            k = key(r)
            if k in rows:
                raise ValueError(f"row {k} was measured twice (shard {i} repeats it)")
            rows[k] = r
    order = list(expect or [])
    missing = [k for k in order if k not in rows]
    if missing:
        raise ValueError("no shard measured " + ", ".join(missing))
    ordered = [rows[k] for k in order] + [r for k, r in rows.items() if k not in set(order)]
    out = dict(first)
    out["results"] = ordered
    out["top"] = {k: v for d in docs for k, v in (d.get("top") or {}).items()}
    dates = [d["date"] for d in docs if d.get("date")]
    if dates:
        out["date"] = max(dates)
    return out


def merge_keep(docs, old):
    """(document, missing rows): like merge(docs, rows of `old`), but a row of `old` that no shard measured keeps its
    old line, marked `measured_at` its commit. ValueError when no shard measured any row."""
    if not any(d.get("results") for d in docs):
        raise ValueError("no shard measured any row; there is no new part to merge")
    order = [key(r) for r in old.get("results", [])]
    seen = {key(r) for d in docs for r in d.get("results", [])}
    missing = [k for k in order if k not in seen]
    old_rows = {key(r): r for r in old.get("results", [])}
    extra = {**{f: docs[0].get(f) for f in SAME}, "results": [dict(old_rows[k], measured_at=old_rows[k].get("measured_at") or old.get("commit"))
                         for k in missing]}
    doc = merge(docs + [extra] if missing else docs, order)
    return doc, missing


def missing_note(doc, missing):
    """The pull request body paragraph naming the rows kept from older runs."""
    at = {key(r): r.get("measured_at") for r in doc["results"]}
    lines = [f"- {k}, kept from {str(at[k])[:10]}" for k in missing]
    return ("Not measured in this run (a part ended over its time limit or without output); "
            "each row keeps its old line, and the next run measures these first:\n\n" + "\n".join(lines) + "\n")


COUNTS = ("instructions", "allocs", "bytes")


def same_counts(old, new):
    """True when `new` has the rows and counts of `old` (the commit, date and environment may differ)."""
    def counts(doc):
        return {key(r): tuple(r.get(c) for c in COUNTS) for r in doc.get("results", [])}
    return counts(old) == counts(new)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("out", nargs="?")
    ap.add_argument("shards", nargs="*")
    ap.add_argument("--expect", help="a baseline whose result rows every shard union must cover")
    ap.add_argument("--keep-missing", action="store_true",
                    help="with --expect: a row no shard measured keeps its old line, marked measured_at")
    ap.add_argument("--missing-out", metavar="FILE", help="with --keep-missing: write the missing-rows note here")
    ap.add_argument("--same", nargs=2, metavar=("OLD", "NEW"), help="exit 0 when no count differs")
    a = ap.parse_args(argv)
    if a.same:
        docs = []
        for p in a.same:
            with open(p) as f:
                docs.append(json.load(f))
        same = same_counts(*docs)
        print("bench-merge: " + ("no count moved" if same else "a count moved"))
        return 0 if same else 1
    if not a.out or not a.shards:
        ap.error("OUT and at least one SHARD are required")
    docs = []
    for p in a.shards:
        with open(p) as f:
            docs.append(json.load(f))
    expect = old = None
    if a.expect:
        with open(a.expect) as f:
            old = json.load(f)
        expect = [key(r) for r in old.get("results", [])]
    missing = []
    try:
        if a.keep_missing:
            if old is None:
                ap.error("--keep-missing needs --expect")
            doc, missing = merge_keep(docs, old)
        else:
            doc = merge(docs, expect)
    except ValueError as e:
        print(f"bench-merge: FAIL: {e}")
        return 1
    with open(a.out, "w") as f:
        json.dump(doc, f, indent=1)
        f.write("\n")
    print(f"bench-merge: {len(a.shards)} shards, {len(doc['results'])} rows -> {a.out}")
    if missing:
        if a.missing_out:
            with open(a.missing_out, "w") as f:
                f.write(missing_note(doc, missing))
        print(f"bench-merge: MISSING {len(missing)} rows kept from older runs: {', '.join(missing)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
