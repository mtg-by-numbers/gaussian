#!/usr/bin/env python3
"""Which compiled cards to audit next, and what to ask of each (docs/agents/skills/card-audit).

  audit_next.py status  --ledger L [common]          how many cards are audited, and with what evidence the rest stands
  audit_next.py next N  --ledger L [common]          the N cards at most risk, as JSON lines: text, evidence, questions
  audit_next.py show    ID...   [--release DIR]      how the card data reads each card: a tree, one line a face
  audit_next.py add     --ledger L --commit C FILE   append verdicts (id, verdict, note; tab-separated), checked first

Common: --release DIR (default .cards/oracle-grammar), --compiled IDS, --first IDS (cards that come first, e.g. a
format; repeatable), --outside JSON ({"passed": {...}, "failed": {...}}: Oracle id to cases of an outside suite),
--suspect IDS (cards that a machine check names). The ledger is a tab-separated file: id, checklist version, commit,
verdict, note. A verdict is `right` (played), `read` (nothing played), `wrong #ISSUE` or `unsure`; a card is due again
when its last verdict is one of the last two, or when an item was added to the checklist since.
"""
import argparse
import gzip
import json
import re
import sys
import tomllib
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CHECKLIST = ROOT / "docs/agents/skills/card-audit/checklist.toml"
VERDICT = re.compile(r"right|read|unsure|wrong #\d+")
UUID = re.compile(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}")


def ids(path):
    """The Oracle ids of a file, one a line (more columns may follow)."""
    return {m.group() for line in Path(path).read_text().splitlines() if (m := UUID.match(line))}


def texts(release):
    """Oracle id to the text of every face, from the release's source file."""
    out = {}
    with gzip.open(Path(release) / "oracle-source.jsonl.gz", "rt") as f:
        for line in f:
            c = json.loads(line)
            faces = c.get("card_faces") or [c]
            oid = c.get("oracle_id") or faces[0].get("oracle_id")
            if oid and c.get("layout") != "art_series":
                keys = ("name", "mana_cost", "type_line", "oracle_text", "power", "toughness")
                out[oid] = [{k: x[k] for k in keys if x.get(k)} for x in faces]
    return out


def trees(release, want):
    """The reading of each face of the cards whose id begins with one of `want`, without its empty members."""
    def bare(x):
        if isinstance(x, dict):
            return {k: y for k, v in x.items() if (y := bare(v)) not in (None, [], {}, "", False)}
        return [bare(v) for v in x] if isinstance(x, list) else x

    with gzip.open(Path(release) / "faces.jsonl.gz", "rt") as f:
        for line in f:
            if any(w in line[:600] for w in want):
                row = json.loads(line)
                oid = row["identity"]["provider_id"]
                if oid.startswith(tuple(want)):
                    yield oid, row["identity"]["face_index"], [bare(r.get("card")) for r in row["readings"]]


def boards(root):
    """How many boards of the corpus bring each card into a game (a board that only defines it does not count)."""
    n = Counter()
    for p in Path(root).rglob("*.scn"):
        t = p.read_text()
        for name, oid in re.findall(r'^def "([^"]+)" oracle (\S+)', t, re.M):
            n[oid] += bool(re.search(r'^(?!def |#).*"%s"' % re.escape(name), t, re.M))
    return n


def ledger(path):
    """Oracle id to its last row (version, commit, verdict, note)."""
    p = Path(path)
    rows = [x.split("\t") for x in p.read_text().splitlines()] if p.exists() else []
    return {r[0]: r[1:] for r in rows}


def questions(items, faces):
    """The checklist items whose pattern the card's text meets."""
    t = "\n".join(x.get("type_line", "") + "\n" + x.get("oracle_text", "") for x in faces).lower()
    return [i["id"] for i in items if re.search(i["applies"], t)]


def risk(e, asked):
    """Higher comes first: a named suspect, then a card that nothing proves, then a wordy one."""
    return 1000 * e["failed"] + 500 * e["suspect"] + 300 * e["first"] + 200 * (not e["boards"] and not e["passed"]) + asked


def due(row, version):
    return row is None or row[2] not in ("right", "read") or int(row[0]) < version


def add(a, version):
    rows = [x.split("\t") for x in Path(a.file).read_text().splitlines() if x.strip()]
    bad = [r for r in rows if len(r) != 3 or not UUID.fullmatch(r[0]) or not VERDICT.fullmatch(r[1]) or not r[2].strip()]
    if bad or not rows:
        sys.exit(f"audit: nothing written; each row is id, right|read|unsure|wrong #N, note: {bad[:3] or 'no rows'}")
    with open(a.ledger, "a") as f:
        f.writelines("\t".join((r[0], str(version), a.commit, r[1], r[2])) + "\n" for r in rows)
    print(f"audit: {len(rows)} written: {dict(Counter(r[1].split()[0] for r in rows))}")


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("what", choices=("status", "next", "show", "add"))
    p.add_argument("args", nargs="*", help="N for next, ids for show, the verdict file for add")
    p.add_argument("--ledger")
    p.add_argument("--release", default=ROOT / ".cards/oracle-grammar")
    p.add_argument("--compiled", default=ROOT / "crates/gx-compile/tests/census.ids")
    p.add_argument("--scenarios", default=ROOT / "scenarios")
    p.add_argument("--first", action="append", default=[])
    p.add_argument("--outside")
    p.add_argument("--suspect")
    p.add_argument("--commit")
    a = p.parse_args(argv)
    if a.what == "show":
        for oid, face, tree in trees(a.release, a.args or p.error("show needs ids")):
            print(oid, face, json.dumps(tree, ensure_ascii=False, separators=(",", ":")))
        return None
    if not a.ledger:
        p.error("name the --ledger")
    a.file = a.args[0] if a.args else None
    doc = tomllib.loads(CHECKLIST.read_text())
    if a.what == "add":
        if not a.file or not a.commit:
            p.error("add needs a verdict file and --commit")
        return add(a, doc["version"])
    on, text, seen, n = ids(a.compiled), texts(a.release), ledger(a.ledger), boards(a.scenarios)
    out = json.loads(Path(a.outside).read_text()) if a.outside else {"passed": {}, "failed": {}}
    sus = ids(a.suspect) if a.suspect else set()
    first = set().union(*(ids(x) for x in a.first))
    ev = {i: {"boards": n[i], "passed": len(out["passed"].get(i, ())), "failed": out["failed"].get(i, []),
              "suspect": i in sus, "first": i in first} for i in on if i in text}
    for e in ev.values():
        e["failed_cases"], e["failed"] = e["failed"], len(e["failed"]) > 0
    todo = [i for i in ev if due(seen.get(i), doc["version"])]
    if a.what == "status":
        none = sum(not ev[i]["boards"] and not ev[i]["passed"] for i in todo)
        last = Counter(r[2].split()[0] for i, r in seen.items() if i in ev)
        print(f"{len(ev)} compiled cards; last verdict: {dict(last)}; due {len(todo)}, of them {none} with no board and no outside case, "
              f"{sum(ev[i]['failed'] for i in todo)} that fail an outside case, {sum(ev[i]['suspect'] for i in todo)} suspects")
        if len(on) != len(ev):
            print(f"{len(on) - len(ev)} compiled ids are not in the release")
        return None
    ask = {i: questions(doc["item"], text[i]) for i in todo}
    for i in sorted(todo, key=lambda i: (-risk(ev[i], len(ask[i])), i))[: int(a.file or 40)]:
        print(json.dumps({"id": i, "faces": text[i], "evidence": ev[i], "ask": ask[i]}, ensure_ascii=False))
    return None


if __name__ == "__main__":
    main()
