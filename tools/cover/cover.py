#!/usr/bin/env python3
"""Coverage table and queries: what each deck list still needs, at a known commit.

  cover.py refresh [--tree PATH]       build the table (runs the `support_rows` test)
  cover.py status                      the table's commit, release, totals
  cover.py deck N [--by reason|card] [--names]
  cover.py reasons [--decks N,N | --all | --pool] [--order progress|cards|finish] [--layer L]
  cover.py card ID...                  stage and every reason, per Oracle id

Every answer starts with the engine commit, the release tag, how many commits the table is behind
origin/main and how many of those touch gx-front, gx-compile, gx-ir or gx-prog. Output holds Oracle
ids and list numbers; `--names` (deck only) adds card names from the local list files and says
they are not for pasting. `--json` prints the same answer as one JSON object.

The table is `~/.cache/gaussian/cover/<sha12>-<release>/` (`GX_COVER_DIR` moves it): `cards.tsv`
(`oracle_id stage layer reasons`, from `crates/gx-compile/tests/support_rows.rs`) and `meta.json`.
Lists are `$GX_DECKS_DIR/precons/NNN.ids.tsv`, else `~/.cache/gaussian/decks/precons`. The
newest 8 tables are kept. Standard library only. Page: docs/agents/coverage.md.
"""

import argparse
import datetime
import json
import os
import re
import shutil
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
KEEP = 8
MIN_GB = 12
RELEVANT = ["crates/gx-front", "crates/gx-compile", "crates/gx-ir", "crates/gx-prog"]
STAGES = ("compiled", "lowered", "not_lowered")
LAYERS = ("front", "engine", "compile")
NOT_FOR_PASTING = "names are from the local list files: not for pasting into issues, pull requests or tracked files"


class Fail(Exception):
    """An answer that is an error: a code, one sentence, the next command."""

    def __init__(self, code, text, nxt=""):
        super().__init__(text)
        self.code, self.text, self.nxt = code, text, nxt


def slurp(path):
    with open(path) as f:
        return f.read()


def cover_dir():
    return os.environ.get("GX_COVER_DIR") or os.path.join(os.path.expanduser("~"), ".cache", "gaussian", "cover")


def decks_dir():
    base = os.environ.get("GX_DECKS_DIR") or os.path.join(os.path.expanduser("~"), ".cache", "gaussian", "decks")
    return os.path.join(base, "precons")


def git(tree, *args):
    p = subprocess.run(["git", "-C", tree, *args], capture_output=True, text=True)
    return p.stdout.strip() if p.returncode == 0 else None


def pin(tree):
    """The release tag the tree's front end pins (`TAG` in `crates/gx-front/src/ogram.rs`)."""
    try:
        text = slurp(os.path.join(tree, "crates", "gx-front", "src", "ogram.rs"))
    except OSError:
        return None
    m = re.search(r'^pub const TAG: &str = "(.*)";', text, re.M)
    return m.group(1) if m else None


def layer_of(reason):
    for p in ("engine", "compile"):
        if reason.startswith(p + ":"):
            return p
    return "front"


def tables():
    """Table directories with a readable `meta.json`, newest first."""
    out = []
    base = cover_dir()
    for name in sorted(os.listdir(base)) if os.path.isdir(base) else []:
        try:
            meta = json.loads(slurp(os.path.join(base, name, "meta.json")))
        except (OSError, ValueError):
            continue
        out.append((meta.get("made_at", ""), name, meta))
    return [(os.path.join(base, n), m) for _, n, m in sorted(out, reverse=True)]


def load_table(tree=ROOT):
    """The newest table for the release the tree pins: (meta, cards). Cards: id -> (stage, reasons)."""
    want = pin(tree)
    have = tables()
    if not have:
        raise Fail("NO_TABLE", "there is no coverage table yet", "python3 tools/cover/cover.py refresh")
    ok = [(d, m) for d, m in have if want is None or m.get("release") == want]
    if not ok:
        raise Fail("RELEASE_MISMATCH",
                   f"the tables are for release {have[0][1].get('release')}, the tree pins {want}",
                   "bash tools/cards/fetch.sh && python3 tools/cover/cover.py refresh")
    d, meta = ok[0]
    cards = {}
    try:
        lines = slurp(os.path.join(d, "cards.tsv")).split("\n")
    except OSError:
        raise Fail("NO_TABLE", f"the table {os.path.basename(d)} has no cards.tsv", "python3 tools/cover/cover.py refresh")
    for line in lines[1:]:
        f = line.split("\t")
        if len(f) == 4:
            cards[f[0]] = (f[1], [] if f[3] == "-" else f[3].split(";"))
    return meta, cards, d


def envelope(meta, tree=ROOT):
    sha = meta.get("sha", "")
    behind = rel = None
    if sha and git(tree, "cat-file", "-e", sha + "^{commit}") is not None:
        n = git(tree, "rev-list", "--count", f"{sha}..origin/main")
        r = git(tree, "rev-list", "--count", f"{sha}..origin/main", "--", *RELEVANT)
        behind = int(n) if n is not None else None
        rel = int(r) if r is not None else None
    return {"engine": {"sha": sha[:9], "dirty": bool(meta.get("dirty")), "behind_main": behind,
                       "behind_relevant": rel},
            "release": meta.get("release"), "made_at": meta.get("made_at"), "private": False}


def read_deck(n):
    """A list's rows (count, id, section) from `NNN.ids.tsv`, with the row-aligned names when the
    text file lines up with them, else None."""
    if not re.fullmatch(r"[0-9]{1,4}", n):
        raise Fail("BAD_INPUT", f"a list is a number, not {n!r}", "")
    stem = n.zfill(3)
    path = os.path.join(decks_dir(), stem + ".ids.tsv")
    try:
        text = slurp(path)
    except OSError:
        raise Fail("UNKNOWN_DECK", f"no list {stem} in {decks_dir()}", "ls " + decks_dir())
    rows = []
    for line in text.splitlines():
        f = line.split("\t")
        if len(f) >= 2 and f[0].isdigit():
            rows.append((int(f[0]), f[1], f[2] if len(f) > 2 else "deck"))
    names = None
    try:
        lines = [l.strip() for l in slurp(os.path.join(decks_dir(), stem + ".txt")).splitlines()]
        got = [l.split(None, 1)[1] for l in lines if re.match(r"^[0-9]+\s", l)]
        if len(got) == len(rows):
            names = got
    except OSError:
        pass
    return stem, rows, names


def all_decks():
    d = decks_dir()
    names = sorted(f[:-8] for f in os.listdir(d) if re.fullmatch(r"[0-9]{3,4}\.ids\.tsv", f)) if os.path.isdir(d) else []
    return names


def rank(cards, lists, layer=None, order="progress"):
    """Reasons ranked over `lists` ({stem: rows}); `lists` None ranks the whole table.

    cards: distinct cards holding the reason; cards_alone: those where it is the only reason;
    decks: lists holding such a card; decks_alone: lists whose every refused card has this reason
    and no other (fixing it alone completes the list); slots: copies in the lists."""
    acc = {}
    per_deck = {}
    if lists is None:
        units = {"": [(1, i, "deck") for i in cards]}
    else:
        units = lists
    for stem, rows in units.items():
        for count, oid, _ in rows:
            st = cards.get(oid)
            if not st or not st[1]:
                continue
            rs = sorted(set(st[1]))
            per_deck.setdefault(stem, []).append(set(rs))
            for r in rs:
                if layer and layer_of(r) != layer:
                    continue
                a = acc.setdefault(r, {"cards": set(), "alone": set(), "decks": set(), "slots": 0})
                a["cards"].add(oid)
                a["slots"] += count
                a["decks"].add(stem)
                if rs == [r]:
                    a["alone"].add(oid)
    out = []
    for r, a in acc.items():
        whole = sum(1 for stem in a["decks"] if all(s == {r} for s in per_deck[stem])) if lists is not None else 0
        out.append({"reason": r, "layer": layer_of(r), "cards": len(a["cards"]), "cards_alone": len(a["alone"]),
                    "decks": len(a["decks"]) if lists is not None else 0, "decks_alone": whole,
                    "slots": a["slots"]})
    key = {"progress": lambda x: (-x["cards_alone"], -x["cards"]),
           "cards": lambda x: (-x["cards"], -x["cards_alone"]),
           "finish": lambda x: (-x["decks_alone"], -x["decks"], -x["cards_alone"])}[order]
    return sorted(out, key=lambda x: (key(x), x["reason"]))


def cmd_status(args):
    meta, cards, d = load_table()
    n = {s: 0 for s in STAGES}
    for st, _ in cards.values():
        n[st] = n.get(st, 0) + 1
    return {**envelope(meta), "table": d, "cards": len(cards), "stages": n, "lists": len(all_decks()),
            "refresh": "python3 tools/cover/cover.py refresh"}


def cmd_deck(args):
    meta, cards, d = load_table()
    stem, rows, names = read_deck(args.deck)
    unknown = sorted({oid for _, oid, _ in rows if oid not in cards})
    slots = {"total": 0, "compiled": 0, "blocked": 0, "unknown": 0}
    commander = []
    blocked = {}
    for i, (count, oid, section) in enumerate(rows):
        st = cards.get(oid)
        slots["total"] += count
        if st is None:
            slots["unknown"] += count
        elif st[0] == "compiled":
            slots["compiled"] += count
        else:
            slots["blocked"] += count
            b = blocked.setdefault(oid, {"id": oid, "count": 0, "stage": st[0], "reasons": st[1]})
            b["count"] += count
            if names:
                b["name"] = names[i]
        if section == "commander":
            commander.append({"id": oid, "stage": st[0] if st else "unknown"})
    out = {**envelope(meta), "list": stem, "slots": slots, "commander": commander, "unknown_ids": unknown}
    if args.by == "card":
        out["cards"] = sorted(blocked.values(), key=lambda b: (len(b["reasons"]), b["id"]))[:args.limit]
    else:
        out["reasons"] = rank(cards, {stem: rows}, order="progress")[:args.limit]
    if args.names:
        out["notes"] = [NOT_FOR_PASTING] if names else ["names unavailable: the .txt file is missing or does not line up with the ids"]
    elif "cards" in out:
        for b in out["cards"]:
            b.pop("name", None)
    return out


def cmd_reasons(args):
    meta, cards, d = load_table()
    if args.layer and args.layer not in LAYERS:
        raise Fail("BAD_INPUT", f"layer is one of {', '.join(LAYERS)}", "")
    if args.decks:
        stems = [read_deck(n.strip())[0] for n in args.decks.split(",") if n.strip()]
        scope = f"lists {','.join(stems)}"
    elif args.pool:
        stems, scope = None, "pool"
    else:
        stems, scope = all_decks(), "all lists"
        if not stems:
            raise Fail("UNKNOWN_DECK", f"no lists in {decks_dir()}", "use --pool to rank the whole table")
    lists = None if stems is None else {s: read_deck(s)[1] for s in stems}
    rows = rank(cards, lists, args.layer, args.order)
    return {**envelope(meta), "scope": scope, "order": args.order, "total": len(rows), "reasons": rows[:args.limit]}


def cmd_card(args):
    meta, cards, d = load_table()
    out = []
    for oid in args.ids:
        if oid not in cards:
            raise Fail("UNKNOWN_CARD", f"{oid} is not in the table (names are not looked up)", "python3 tools/cover/cover.py status")
        st, rs = cards[oid]
        out.append({"id": oid, "stage": st, "reasons": rs})
    return {**envelope(meta), "cards": out}


def free_gb():
    try:
        for line in slurp("/proc/meminfo").splitlines():
            if line.startswith("MemAvailable:"):
                return int(line.split()[1]) / 1048576
    except OSError:
        pass
    return None


def cmd_refresh(args):
    tree = os.path.abspath(args.tree)
    tag = pin(tree)
    if not tag:
        raise Fail("BAD_INPUT", f"{tree} has no crates/gx-front/src/ogram.rs with a pinned release", "")
    link = os.path.join(tree, ".cards", "oracle-grammar")
    here = os.environ.get("GX_ORACLE_DIR") or (os.path.realpath(link) if os.path.exists(link) else None)
    if here is not None and os.path.basename(here.rstrip("/")) != tag:
        raise Fail("RELEASE_MISMATCH", f"the linked card data is {os.path.basename(here)}, the tree pins {tag}",
                   f"cd {tree} && bash tools/cards/fetch.sh")
    gb = free_gb()
    if gb is not None and gb < MIN_GB:
        raise Fail("BAD_INPUT", f"{gb:.0f} GB available, a build needs {MIN_GB}: wait, then run again", "free -g")
    sha = git(tree, "rev-parse", "HEAD") or ""
    dirty = bool(git(tree, "status", "--porcelain", "--untracked-files=no"))
    name = f"{sha[:12]}{'-dirty' if dirty else ''}-{tag}"
    final = os.path.join(cover_dir(), name)
    tmp = final + ".tmp"
    shutil.rmtree(tmp, ignore_errors=True)
    os.makedirs(tmp)
    env = dict(os.environ, GX_SUPPORT_OUT=tmp, CARGO_BUILD_JOBS="4", CARGO_INCREMENTAL="0")
    cmd = ["nice", "-n", "10", "cargo", "test", "-q", "-p", "gx-compile", "--test", "tests", "--",
           "--nocapture", "--exact", "support_rows::support_rows"]
    p = subprocess.run(cmd, cwd=tree, env=env, capture_output=True, text=True)
    src = os.path.join(tmp, "support-reasons.tsv")
    if p.returncode or not os.path.exists(src):
        shutil.rmtree(tmp, ignore_errors=True)
        last = (p.stdout + p.stderr).strip().splitlines()[-1:]
        raise Fail("NO_TABLE", "the support_rows test wrote no table (is the card release linked in .cards/?) "
                   + " ".join(last), "bash tools/cards/fetch.sh")
    os.replace(src, os.path.join(tmp, "cards.tsv"))
    for extra in os.listdir(tmp):
        if extra not in ("cards.tsv",):
            os.remove(os.path.join(tmp, extra))
    n = len(slurp(os.path.join(tmp, "cards.tsv")).splitlines()) - 1
    meta = {"sha": sha, "dirty": dirty, "release": tag, "cards": n,
            "made_at": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
            "source_id": f"t-{sha[:9]}-{tag.split('-')[3] if tag.count('-') > 3 else tag}"}
    with open(os.path.join(tmp, "meta.json"), "w") as f:
        json.dump(meta, f, indent=1)
    shutil.rmtree(final, ignore_errors=True)
    os.rename(tmp, final)
    for d, _ in tables()[KEEP:]:
        shutil.rmtree(d, ignore_errors=True)
    return {**envelope(meta, tree), "table": final, "cards": n}


def text(ans):
    """The plain-text form of an answer: the envelope line first."""
    e = ans["engine"]
    head = (f"engine {e['sha']}{' dirty' if e['dirty'] else ''}  release {ans['release']}  "
            f"behind main {e['behind_main']}, of which touch front/compile/ir/prog {e['behind_relevant']}  "
            f"made {ans['made_at']}")
    out = [head]
    for k in ("table", "scope", "list", "order", "cards", "lists", "total"):
        if k in ans and not isinstance(ans[k], (list, dict)):
            out.append(f"{k}: {ans[k]}")
    for k in ("stages", "slots"):
        if k in ans:
            out.append(f"{k}: " + " ".join(f"{a}={b}" for a, b in ans[k].items()))
    if ans.get("commander"):
        out.append("commander: " + ", ".join(f"{c['id']} {c['stage']}" for c in ans["commander"]))
    if ans.get("unknown_ids"):
        out.append("ids not in the table: " + " ".join(ans["unknown_ids"]))
    if "reasons" in ans and ans["reasons"] and isinstance(ans["reasons"][0], dict):
        out.append("cards\talone\tdecks\tfinish\tslots\tlayer\treason")
        for r in ans["reasons"]:
            out.append(f"{r['cards']}\t{r['cards_alone']}\t{r['decks']}\t{r['decks_alone']}\t{r['slots']}\t{r['layer']}\t{r['reason']}")
    for c in ans.get("cards", []) if isinstance(ans.get("cards"), list) else []:
        n = f" x{c['count']}" if "count" in c else ""
        nm = f" {c['name']}" if "name" in c else ""
        out.append(f"{c['id']}{n}{nm}\t{c['stage']}\t{';'.join(c['reasons']) or '-'}")
    out += [f"note: {n}" for n in ans.get("notes", [])]
    if "refresh" in ans:
        out.append("refresh: " + ans["refresh"])
    return "\n".join(out)


def parser():
    p = argparse.ArgumentParser(prog="cover.py", description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--json", action="store_true")
    sub = p.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("refresh")
    r.add_argument("--tree", default=ROOT)
    sub.add_parser("status")
    d = sub.add_parser("deck")
    d.add_argument("deck")
    d.add_argument("--by", choices=("reason", "card"), default="reason")
    d.add_argument("--names", action="store_true")
    d.add_argument("--limit", type=int, default=20)
    q = sub.add_parser("reasons")
    g = q.add_mutually_exclusive_group()
    g.add_argument("--decks")
    g.add_argument("--all", action="store_true")
    g.add_argument("--pool", action="store_true")
    q.add_argument("--order", choices=("progress", "cards", "finish"), default="progress")
    q.add_argument("--layer")
    q.add_argument("--limit", type=int, default=20)
    c = sub.add_parser("card")
    c.add_argument("ids", nargs="+")
    return p


def main(argv):
    args = parser().parse_args(argv)
    run = {"refresh": cmd_refresh, "status": cmd_status, "deck": cmd_deck, "reasons": cmd_reasons, "card": cmd_card}
    try:
        ans = run[args.cmd](args)
    except Fail as e:
        if args.json:
            print(json.dumps({"isError": True, "code": e.code, "text": e.text, "next": e.nxt}))
        else:
            print(f"error {e.code}: {e.text}" + (f"\nnext: {e.nxt}" if e.nxt else ""))
        return 2
    print(json.dumps(ans, indent=1) if args.json else text(ans))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
