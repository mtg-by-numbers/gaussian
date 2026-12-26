#!/usr/bin/env python3
"""Object shapes from the card grammar's IR: the facts of a card's abilities that the rule
modules read (ALPHABET.md, "Object shapes from the card IR").

    python3 tools/tla/rules/ir.py census [--dir RELEASE]     # shapes and how many abilities have each
    python3 tools/tla/rules/ir.py tla [--dir RELEASE]        # the shapes as a TLA+ set, for a model's Sh

A shape is `[tg, iif]`: the spell or ability has targets (`announcement.targets` not empty);
a triggered ability has an intervening condition (`intervening_if` present). Only abilities
that use the stack have a shape: spells, activated abilities, triggered abilities. The release
folder is `$GX_ORACLE_DIR` (the card-data release, `tools/cards/fetch.sh`); a face with no
reading is counted as not covered. No card name or text is printed.
"""
import argparse
import collections
import gzip
import json
import os
import sys
from pathlib import Path

STACK_KINDS = ("Spell", "Activated", "Triggered")
WRAPPERS = ("WithPresentation", "Scoped")


def unwrap(ability):
    while isinstance(ability, dict) and ability.get("kind") in WRAPPERS:
        ability = ability["args"]["ability"]
    return ability


def shape(ability):
    """(kind, tg, iif) of one stack ability, or None when it does not use the stack."""
    ability = unwrap(ability)
    kind = ability.get("kind") if isinstance(ability, dict) else None
    if kind not in STACK_KINDS:
        return None
    args = ability.get("args") or {}
    announcement = args.get("announcement") or {}
    tg = bool(announcement.get("targets"))
    iif = kind == "Triggered" and args.get("intervening_if") is not None
    return kind, tg, iif


def census(release):
    shapes = collections.Counter()
    faces = read = with_stack = 0
    with gzip.open(Path(release) / "faces.jsonl.gz", "rt", encoding="utf-8") as f:
        for line in f:
            faces += 1
            readings = json.loads(line).get("readings") or []
            if not readings:
                continue
            read += 1
            found = [s for s in map(shape, readings[0]["card"].get("abilities", [])) if s]
            with_stack += bool(found)
            shapes.update(found)
    return {"faces": faces, "read": read, "with_stack": with_stack, "shapes": shapes}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("cmd", choices=["census", "tla"])
    ap.add_argument("--dir", default=os.environ.get("GX_ORACLE_DIR"))
    args = ap.parse_args()
    if not args.dir:
        sys.exit("ir.py: no release folder: set GX_ORACLE_DIR or pass --dir")
    c = census(args.dir)
    pairs = sorted({(tg, iif) for _, tg, iif in c["shapes"]})
    if args.cmd == "tla":
        rows = ", ".join(f"[tg |-> {str(tg).upper()}, iif |-> {str(iif).upper()}]" for tg, iif in pairs)
        print(f"Shapes == {{ {rows} }}")
        return
    print(f"ir\tfaces={c['faces']}\twith a reading={c['read']}\twith a stack ability={c['with_stack']}\t"
          f"stack abilities={sum(c['shapes'].values())}\tdistinct shapes [tg, iif]={len(pairs)}")
    for (kind, tg, iif), n in sorted(c["shapes"].items(), key=lambda kv: (-kv[1], kv[0])):
        print(f"shape\t{kind}\ttg={str(tg).lower()}\tiif={str(iif).lower()}\t{n}")


if __name__ == "__main__":
    main()
