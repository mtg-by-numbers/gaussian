#!/usr/bin/env python3
"""The named sources a roadmap row's numbers are read from: no count in docs/roadmap.json is typed.

A row's `from` is a template, `{source.key:format}`, filled when the page is drawn:

  "from": "{m1.compiled:,} of {m1.cards:,} cards compile; {m1.blocked} cards blocked"

Sources and their keys (every value an integer unless noted):

  ledger.<state>        the CR ledger counts (follows, ids, not-impl, partial, n/a, deferred) of the newest
  census.<count>        analytics row (docs/hld/spec/analytics.json; the pages workflow's `measure` job
  bench.<bench>_<seats> re-measures it on main at every publish): census cards, lowered, compiled; a bench
                        baseline row's instructions per decision (a float), e.g. bench.transition_4
  m1.<count>            the four committed M1 lists (crates/gx-bench/tests/m1, the `m1_progress` test):
                        cards, compiled, blocked (distinct cards the link refuses), decks, decks_clear
                        (decks with no blocked card), and m1.<list>.cards/compiled/blocked per list
  bugs.<count>          issues labelled `bug`: open, closed, total
  stories.<count>       issues labelled `kind/story`: open, closed, total
  milestone.<n>.<count> the issues of milestone n: open, closed, total

The ledger, census and bench sources are files in the tree, so the committed chart and table
(tools/site/roadmap.py, offline) fill them from the committed snapshot. The M1 and GitHub sources
exist only when the site builds: the pages workflow's `m1` job runs the test and writes its counts
(GX_M1_FILE), and its `waves` step reads the issues (tools/site/roadmap_live.py). Offline a row
that needs one says "measured when the site builds" in place of a number, so no stale count is
ever committed.

  python3 tools/site/roadmap_sources.py m1 --commit SHA --out FILE < test-output
        parse the `m1_progress` test's printed lines into the M1 source file (the pages workflow)
"""
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
import manifest  # noqa: E402  (one row per published number)

M1_ENV = "GX_M1_FILE"
M1_COMMAND = "cargo test -q -p gx-bench --test tests m1_precons::m1_progress -- --nocapture --exact"
PLACEHOLDER = re.compile(r"\{([A-Za-z][A-Za-z0-9_.]*)(?::([^{}]*))?\}")
LABELS = {"bugs": "bug", "stories": "kind/story"}
UNMEASURED = "measured when the site builds"


# ---------------------------------------------------------------- the M1 lists

LIST_LINE = re.compile(r"^m1_progress: (\S+) cards=(\d+) compiled=(\d+) blocked=(\d+)\s*$")
LINK_OK = re.compile(r"^m1_progress: link ok cards=(\d+)")
LINK_REFUSED = re.compile(r"^m1_progress: link refused: (\d+) cards? blocked")


def m1_parse(stdout, commit):
    """The M1 source file's content from the `m1_progress` test's lines, or None when it printed no list
    (a skip: no card release, no lists)."""
    lists, blocked = {}, None
    for line in stdout.splitlines():
        m = LIST_LINE.match(line.strip())
        if m and m.group(1).startswith("plus-"):
            continue  # an M1+ list (tools/ci/m1_floors.py reads those), not one of the four M1 lists
        if m:
            lists[m.group(1)] = {"cards": int(m.group(2)), "compiled": int(m.group(3)), "blocked": int(m.group(4))}
        elif LINK_OK.match(line.strip()):
            blocked = 0
        else:
            m = LINK_REFUSED.match(line.strip())
            if m:
                blocked = int(m.group(1))
    if not lists:
        return None
    total = {k: sum(v[k] for v in lists.values()) for k in ("cards", "compiled")}
    return {"commit": commit, "command": M1_COMMAND, "lists": lists, **total,
            # a card blocked in two lists is one card: the link line counts distinct cards
            "blocked": blocked if blocked is not None else sum(v["blocked"] for v in lists.values()),
            "decks": len(lists), "decks_clear": sum(1 for v in lists.values() if v["blocked"] == 0)}


def m1_values(path):
    """({"m1.<key>": value}, commit) from an M1 source file, or ({}, None) when there is none."""
    if not path or not os.path.exists(path):
        return {}, None
    doc = manifest.load(path, lambda ctx: (ctx["field"], (ctx["doc"].get("commit") or "-"), "debug test build", M1_COMMAND))
    out = {f"m1.{k}": v for k, v in doc.items() if isinstance(v, (int, float)) and not isinstance(v, bool)}
    for stem, counts in (doc.get("lists") or {}).items():
        out.update({f"m1.{stem}.{k}": v for k, v in counts.items()})
    return out, doc.get("commit")


# ---------------------------------------------------------------- GitHub issues

def github_values(facts):
    """{"bugs.open": n, ...} from the live facts (roadmap_live.fetch); {} without them."""
    if not facts:
        return {}
    out = {}

    def count(prefix, items):
        items = list(items)
        out[f"{prefix}.open"] = sum(1 for i in items if i["state"] == "open")
        out[f"{prefix}.closed"] = sum(1 for i in items if i["state"] == "closed")
        out[f"{prefix}.total"] = len(items)
    issues = (facts.get("issues") or {}).values()
    for prefix, label in LABELS.items():
        count(prefix, (i for i in issues if label in (i.get("labels") or [])))
    for n in sorted({i.get("milestone") for i in issues if i.get("milestone") is not None}):
        count(f"milestone.{n}", (i for i in issues if i.get("milestone") == n))
    return out


# ---------------------------------------------------------------- the analytics row

def analytics_values(doc):
    """({"ledger.follows": n, "census.compiled": n, "bench.transition_4": x, ...}, {what: commit}) from the
    newest row of a loaded (manifest-wrapped) analytics document."""
    last = doc["rows"][-1] if doc.get("rows") else {}
    out, commits = {}, {}
    for part in ("ledger", "census"):
        for k, v in (last.get(part) or {}).items():
            if isinstance(v, (int, float)) and not isinstance(v, bool):
                out[f"{part}.{k}"] = v
    if out and last.get("commit"):
        commits["ledger and census counts"] = last["commit"]
    bench = last.get("bench") or {}
    for k, v in (bench.get("rows") or {}).items():
        out["bench." + k.replace("/", "_")] = v
    if bench.get("rows") and bench.get("baseline"):
        commits["bench counts"] = bench["baseline"]
    return out, commits


# ---------------------------------------------------------------- filling a template

def keys(template):
    return [m.group(1) for m in PLACEHOLDER.finditer(template or "")]


def fill(template, values):
    """The template with every placeholder formatted from `values`, or None when one is missing."""
    if any(k not in values for k in keys(template)):
        return None
    return PLACEHOLDER.sub(lambda m: format(values[m.group(1)], m.group(2) or ""), template)


def source_of(key):
    """The source a key belongs to: "ledger", "census", "bench", "m1" or "github"."""
    head = key.split(".", 1)[0]
    return "github" if head in ("bugs", "stories", "milestone") else head


def main(argv):
    if argv[:1] != ["m1"] or "--out" not in argv:
        print(__doc__)
        return 2
    commit = argv[argv.index("--commit") + 1] if "--commit" in argv else ""
    out = argv[argv.index("--out") + 1]
    doc = m1_parse(sys.stdin.read(), commit)
    if doc is None:
        print("roadmap_sources: the m1_progress test printed no list (skipped?): no file written")
        return 1
    with open(out, "w", encoding="utf-8") as f:
        json.dump(doc, f, indent=1, sort_keys=True)
        f.write("\n")
    print(f"roadmap_sources: M1 {doc['compiled']} of {doc['cards']} compile, {doc['blocked']} blocked; wrote {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
