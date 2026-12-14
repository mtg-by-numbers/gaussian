#!/usr/bin/env python3
"""Folds the soak's card ledger into played / dealt / never dealt per card and the deck generator's weights (#5173).

    python3 -I tools/xengine/fuzz/cardledger.py fold --ledger FILE --out DIR [--pool IDS]

`FILE` is `$GX_SOAK_DIR/ledger/ledger.tsv`, written by the soak (crates/gx-bench/examples/play/ledger.rs):
`D<TAB>oracle<TAB>abilities<TAB>games` (the card was in a deck of that many clean games; it has that many activated
abilities) and `U<TAB>oracle<TAB>key<TAB>games` (`land`, `cast` or `a<i>` was used in that many clean games).
`IDS` is the compiled pool (one Oracle id per line); without it the pool is the dealt cards. A card is
`never` dealt, `dealt` (nothing used), `partial` (some key used, not all) or `full` (a land play or a cast, and
every activated ability, used in some clean game). `fold` writes `weights.tsv` (`oracle_id<TAB>weight`, the
file `fuzzdeck.py corpus --weights` reads: never 8, dealt 6, partial 4, full 1) and `report.txt`, and prints
the number that must rise each day: compiled cards with every ability played in a clean game, X of N.
Oracle ids and counts only; never a card name.
"""
import argparse, sys
from pathlib import Path

WEIGHTS = {"never": 8, "dealt": 6, "partial": 4, "full": 1}


def read(text):
    """(dealt {oracle: (abilities, games)}, used {oracle: {key: games}}) from ledger text; a bad line raises ValueError."""
    dealt, used = {}, {}
    for n, raw in enumerate(text.splitlines(), 1):
        if not raw.strip():
            continue
        f = raw.split("\t")
        try:
            if f[0] == "D" and len(f) == 4:
                a, g = dealt.get(f[1], (0, 0))
                dealt[f[1]] = (int(f[2]), g + int(f[3]))
            elif f[0] == "U" and len(f) == 4:
                k = used.setdefault(f[1], {})
                k[f[2]] = k.get(f[2], 0) + int(f[3])
            else:
                raise ValueError("unknown line")
        except ValueError as e:
            raise ValueError(f"ledger line {n}: {e}") from None
    return dealt, used


def state(card, dealt, used):
    """never | dealt | partial | full, for one card."""
    if card not in dealt:
        return "never"
    keys = used.get(card, {})
    need = {f"a{i}" for i in range(dealt[card][0])}
    base = "land" in keys or "cast" in keys
    if need <= keys.keys() and base:
        return "full"
    return "partial" if keys else "dealt"


def fold(text, pool=None):
    """The states of every pool card, and the report text."""
    dealt, used = read(text)
    ids = sorted(set(pool) if pool is not None else dealt)
    states = {c: state(c, dealt, used) for c in ids}
    count = {s: sum(v == s for v in states.values()) for s in WEIGHTS}
    stray = sum(1 for c, ks in used.items() for k in ks
                if k.startswith("a") and (c not in dealt or int(k[1:]) >= dealt[c][0]))
    report = (f"compiled cards with every ability played in a clean game: {count['full']} of {len(ids)}\n"
              f"never dealt {count['never']}, dealt and nothing used {count['dealt']}, partly played {count['partial']}\n"
              f"ability keys past a card's ability count: {stray}\n")
    return states, report


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    f = sub.add_parser("fold")
    for flag in ("--ledger", "--out"):
        f.add_argument(flag, required=True)
    f.add_argument("--pool")
    a = ap.parse_args(argv)
    try:
        pool = None
        if a.pool:
            pool = [ln.strip() for ln in Path(a.pool).read_text().splitlines() if ln.strip() and not ln.startswith("#")]
        states, report = fold(Path(a.ledger).read_text(), pool)
    except (OSError, ValueError) as err:
        print(f"cardledger fold: {err}", file=sys.stderr)
        return 1
    out = Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    (out / "weights.tsv").write_text("".join(f"{c}\t{WEIGHTS[s]}\n" for c, s in sorted(states.items())))
    (out / "report.txt").write_text(report)
    print(report, end="")
    return 0


if __name__ == "__main__":
    sys.exit(main())
