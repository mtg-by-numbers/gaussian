"""card_costs.py: lists every card whose mana cost in partner B's data is not gaussian's (#6130).

    python3 -I tools/xengine/parity/card_costs.py FACTS COSTS

FACTS is gaussian's table (`xengine --list-cards --facts-table`), COSTS the stderr of partner B's driver under `--check`
over a deck that names every card to compare: one `cost` line per card it takes (`third-party/xengine.rs`, `cost_line`).

Prints `ORACLE-ID  OURS  THEIRS  #ISSUE|new` per differing card, tab-separated, then the counts. A card is named by its
Oracle id, never by name. `#ISSUE` is the `cast` row of `game-labels.tsv` for that card: the glue may work round it. Exit 1
when a card is `new`. A cost of nothing and no cost at all (CR 202.1a) read alike: partner B's line does not tell them
apart. Only the front face's cost is compared, of the card a deck listing that name is dealt; a name partner B deals no
card for is not compared.
"""
import os
import re
import sys

_HERE = os.path.dirname(os.path.abspath(__file__))
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)

import game_labels  # noqa: E402

COLOURS = "WUBRGC"
KINDS = ("generic", COLOURS, "hybrid", "{2/c}", "Phyrexian", "hybrid Phyrexian", "X", "snow")


def ours(text):
    """A printed cost (`{3}{B}{B}`) as partner B's line counts one: (generic, (W, U, B, R, G, C), hybrid, {2/c}, Phyrexian,
    hybrid Phyrexian, X, snow)."""
    generic, symbols, n = 0, [0] * 6, [0] * 6
    for s in re.findall(r"\{([^}]*)\}", text):
        parts = s.split("/")
        if s.isdigit():
            generic += int(s)
        elif s in COLOURS and s:
            symbols[COLOURS.index(s)] += 1
        elif s in ("X", "S"):
            n[4 if s == "X" else 5] += 1
        elif parts[-1] == "P" and len(parts) in (2, 3):
            n[len(parts)] += 1
        elif len(parts) == 2:
            n[1 if parts[0] == "2" else 0] += 1
        else:
            raise ValueError(f"unknown symbol {{{s}}}")
    return (generic, tuple(symbols), *n)


def theirs(text):
    """{card name: cost, None where partner B's table has no card of that name} from its `cost` lines."""
    out = {}
    for line in text.splitlines():
        f = line.split("\t")
        if f[0] == "cost" and len(f) > 2:
            out[f[1]] = None if f[2] == "?" else (int(f[2]), tuple(map(int, f[3].split(","))), *map(int, f[4:10]))
    return out


def shown(cost):
    return " ".join(f"{k}={','.join(map(str, v)) if isinstance(v, tuple) else v}" for k, v in zip(KINDS, cost)
                    if v and v != (0,) * 6) or "0"


def differences(facts, costs, known):
    """([(Oracle id, ours, theirs, issue or None)], cards compared, cards partner B lists under no such name)."""
    head, *rows = (l.split("\t") for l in facts.splitlines())
    at = {n: head.index(n) for n in ("oracle_id", "name", "mana_cost")}
    out, compared, unnamed = [], 0, 0
    for r in rows:
        oracle, name = r[at["oracle_id"]], r[at["name"]]
        if name not in costs:
            continue
        if costs[name] is None:
            unnamed += 1
            continue
        compared += 1
        mine = ours(r[at["mana_cost"]])
        if mine != costs[name]:
            out.append((oracle, mine, costs[name], known.get(oracle)))
    return out, compared, unnamed


def main(argv):
    if len(argv) != 2:
        print(__doc__, file=sys.stderr)
        return 2
    known = {o: i for i, kind, o in game_labels.table(game_labels.slurp(_HERE, "game-labels.tsv")) if kind == "cast"}
    diffs, compared, unnamed = differences(game_labels.slurp(argv[0]), theirs(game_labels.slurp(argv[1])), known)
    for oracle, a, b, issue in sorted(diffs):
        print(f"{oracle}\t{shown(a)}\t{shown(b)}\t{'#' + issue if issue else 'new'}")
    new = sum(not d[3] for d in diffs)
    print(f"# {len(diffs)} of {compared} cards compared differ, {new} of them new; {unnamed} not compared (no such name)")
    if not compared:
        print("# nothing compared: no `cost` line names a card of the table")
        return 1
    return 1 if new else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
