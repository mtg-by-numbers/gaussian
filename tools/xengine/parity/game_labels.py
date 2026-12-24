"""game_labels.py: names the known causes among a lockstep batch's differing games, and lists its stopped games.

    python3 -I tools/xengine/parity/game_labels.py DIR --cards RELEASE_DIR [--gids FILE] [--json]

DIR holds one batch: `gx.trace` (written with `--trace-verbose`: its `O` rows list the options), `tp.trace` (as the
batch writes it), `start.jsonl` and `decks/`. `--gids` names game n of the traces by the file's line n. `--cards` is the card-data
release (`oracle-source.jsonl.gz`), read only when a game has the shape of a row of `game-labels.tsv`.

Prints one line per game that is not equal and has something to say, or that used a workaround, tab-separated (JSON lines with `--json`):

    GID  different  #ISSUE   ORACLE-ID          the first difference is the one that issue describes: the options its
                                                shape gives partner B have the number and the hash partner B wrote
    GID  used       #ISSUE   N equal|different|excluded
                                                partner B's adapter worked round that fault of its card data N times
                                                (`J` records); the last word is the comparison's result
    GID  payment    PURPOSE  k=K seat=S OURS COST | THEIRS COST
                                                the first payment made from other sources, where both traces have `M`
                                                records (gaussian's `--pay-trace`, partner B's `--trace-verbose`)
    GID  stopped    REASON   SIDE k=K TEXT      an engine or its adapter stopped (`X` stall, error, refused, panic)

then `# N games used the workaround of #ISSUE, M of them equal`, and `# N TEXT` for each kind of stop, most frequent
first, numbers in the text read as N. An equal game with a use says nothing about that fault, and what differs after a
use may come from it. A label changes no count: a
labelled game is still different, a stopped one still excluded. Cards are named by Oracle id, never by name.

A ref's card is the deal's (ref 16 + 128 * seat + place in hand then library), as partner B's `R` rows relabel it:
after a shuffle, ref `refs[i]` is the card `refs[order[i]]` was.
"""
import argparse
import collections
import gzip
import itertools
import json
import os
import re
import sys

_HERE = os.path.dirname(os.path.abspath(__file__))
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import matched  # noqa: E402
import parity  # noqa: E402

STOPS = ("stall", "error", "refused", "panic")
PASS, CAST, PICK = 0, 0x30, 0xB0
PRIORITY, CHOOSE = 0, 4


def options(text):
    """{(game, k): option codes} of a verbose trace's `O` rows."""
    rows = (l.split("\t") for l in text.splitlines() if l.startswith("O\t"))
    return {(int(r[1]), int(r[2])): [int(c, 16) for c in r[3].split(",") if c] for r in rows}


def payments(text):
    """{game: {(k, n): `M` row}} of a trace, whose `M` rows `matched.strip` drops."""
    out = collections.defaultdict(dict)
    for line in text.splitlines():
        if line.startswith("M\t"):
            r = parity.parse_line(line)
            out[r[1]][(r[2], r[5])] = r
    return out


def table(text):
    return [tuple(l.split("\t")) for l in text.splitlines() if l and not l.startswith("#")]


def options_hash(codes):
    """`canon.rs` options_hash: FNV-1a over the sorted codes, eight little-endian bytes each."""
    h = 0xCBF29CE484222325
    for b in b"".join(c.to_bytes(8, "little") for c in sorted(codes)):
        h = (h ^ b) * 0x100000001B3 % 2**64
    return h


def shown(kind, ra, rb, ours, refs):
    """Whether partner B's options at a first difference (its `D` row `rb`, gaussian's `ra` with the options `ours`) are
    those shape `kind` gives for a card at `refs`. Where gaussian asks another seat or another question it had nothing
    but a pass to offer here."""
    if kind == "pick":
        act, base, asked = PICK, [], CHOOSE
    else:
        act, base, asked = CAST, ours if ra[3:5] == rb[3:5] else [PASS], PRIORITY
    n = rb[6] - len(base)
    if rb[4] != asked or not 0 < n <= len(refs):
        return False
    # A code's last byte: the seat that owns the card, or the one that asks, plus one.
    for some in itertools.combinations(refs, n):
        for seats in {tuple((r - 16) // 128 + 1 for r in some), (rb[3] + 1,) * n}:
            codes = [act << 56 | r << 40 | s for r, s in zip(some, seats)]
            if not set(codes) & set(ours) and options_hash(base + codes) == int(rb[7], 16):
                return True
    return False


def cards_at(start, decks, shuffles, k):
    """{ref: card name} at decision k. `start` is the game's start line, `decks` {file: names in file order}."""
    m = {}
    for seat, s in enumerate(start["seats"]):
        for place, i in enumerate(s["hand"] + s["library"]):
            m[16 + 128 * seat + place] = decks[s["deck"]][i]
    for r in shuffles:
        if r[2] <= k and len(r) == 6 and r[5] != "f":  # no mark: a shuffle with its refs
            old = [m.get(r[5][j]) for j in r[4]]
            m.update(zip(r[5], old))
    return m


def slurp(*path):
    with open(os.path.join(*path), encoding="utf-8") as fh:
        return fh.read()


def deck(text):
    out = []
    for line in text.splitlines():
        n, _, name = line.strip().partition(" ")
        if n.isdigit():
            out += [name] * int(n)
    return out


def oracle_names(release, ids):
    """{Oracle id: every name of that card} for `ids`."""
    out = collections.defaultdict(set)
    with gzip.open(os.path.join(release, "oracle-source.jsonl.gz"), "rt", encoding="utf-8") as fh:
        for line in fh:
            if any(i in line for i in ids):
                c = json.loads(line)
                if c.get("oracle_id") in ids:
                    out[c["oracle_id"]] |= {c["name"], *c["name"].split(" // ")}
    return out


def read(gx, tp):
    """(stops, firsts, used, pays): {game: (reason, side, k, text)}, {game: (gaussian's `D` row at the first difference, its
    options, partner B's `D` row, partner B's shuffles)}, {(game, issue): (workaround uses, result)} and {game: `payment_at`}."""
    pg = [parity.parse_trace(n, matched.strip(t))["games"] for n, t in (("gaussian", gx), ("third-party", tp))]
    shuffles = collections.defaultdict(list)
    for line in tp.splitlines():
        if line.startswith("R\t"):
            r = parity.parse_line(line)
            shuffles[r[1]].append(r)
    ours, paid = options(gx), [payments(t) for t in (gx, tp)]
    stops, firsts, used, pays = {}, {}, {}, {}
    for g in sorted(set(pg[0]) & set(pg[1])):
        a, b = pg[0][g], pg[1][g]
        res = parity.compare_game(a, b)
        pay = parity.payment_at(*({"M": p.get(g, {})} for p in paid))
        if pay:
            pays[g] = pay
        for issue, n in res.get("worked_round", {}).items():
            used[(g, issue)] = (n, {"identical": "equal", "diverged": "different"}.get(res["status"], res["status"]))
        if res["status"] == "excluded" and res.get("reason") in STOPS:
            side, k = next((n, r[2]) for n, s in (("gaussian", a), ("partner B", b)) for r in s["stream"]
                           if r[0] == "X" and r[4:5] == (res["detail"],))
            stops[g] = (res["reason"], side, k, res["detail"])
        elif res["status"] == "diverged":
            i = res["_idx"]
            ra, rb = (s["stream"][i] if i < len(s["stream"]) else ("",) for s in (a, b))
            if ra[0] == rb[0] == "D":
                firsts[g] = (ra, ours.get((g, ra[2]), []), rb, shuffles[g])
    return stops, firsts, used, pays


def labels(firsts, rows, starts, decks, names):
    """{game: (issue, Oracle id)} for the first differences a row of the table explains."""
    out = {}
    for g, (ra, ours, rb, shuffles) in firsts.items():
        at = cards_at(starts[g], decks, shuffles, rb[2])
        for issue, kind, oracle in rows:
            if shown(kind, ra, rb, ours, sorted(r for r, n in at.items() if n in names.get(oracle, ()))):
                out[g] = (issue, oracle)
    return out


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("dir")
    ap.add_argument("--cards", required=True)
    ap.add_argument("--gids")
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args(argv)
    gids = slurp(a.gids).split() if a.gids else None
    gid = lambda g: gids[g] if gids else str(g)  # noqa: E731
    stops, firsts, used, pays = read(slurp(a.dir, "gx.trace"), slurp(a.dir, "tp.trace"))
    rows = table(slurp(_HERE, "game-labels.tsv"))
    named = {}
    if firsts:
        starts = {s["game"]: s for s in map(json.loads, slurp(a.dir, "start.jsonl").splitlines())}
        files = {s["deck"] for g in firsts for s in starts[g]["seats"]}
        decks = {f: deck(slurp(a.dir, "decks", f)) for f in files}
        named = labels(firsts, rows, starts, decks, oracle_names(a.cards, {r[2] for r in rows}))
    out = [(gid(g), "different", "#" + i, o) for g, (i, o) in sorted(named.items())]
    out += [(gid(g), "used", "#" + i, f"{n} {status}") for (g, i), (n, status) in sorted(used.items())]
    for g, p in sorted(pays.items()):
        sides = " | ".join(f"{s} {c}" for s, c in zip(p["steps"], p["cost"]))
        out.append((gid(g), "payment", p["purpose"], f"k={p['k']} seat={p['seat']} {sides}"))
    out += [(gid(g), "stopped", why, f"{side} k={k} {t}") for g, (why, side, k, t) in sorted(stops.items())]
    for r in out:
        print(json.dumps(dict(zip(("gid", "status", "label", "detail"), r))) if a.json else "\t".join(r))
    if not a.json:
        for i in sorted({i for _, i in used}):
            ends = [status for (_, j), (_, status) in used.items() if j == i]
            print(f"# {len(ends)} games used the workaround of #{i}, {ends.count('equal')} of them equal")
        kinds = collections.Counter(re.sub(r"\d+", "N", f"{s} {t}") for _, s, _, t in stops.values())
        for t, n in kinds.most_common():
            print(f"# {n} {t}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
