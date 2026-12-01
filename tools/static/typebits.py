#!/usr/bin/env python3
"""Refuse a hand-written card-type bit constant in a crate's tests or benches.

    python3 tools/static/typebits.py [--root DIR]

The real bits live in `gx_compile::layout::types` (ARTIFACT, BATTLE, CREATURE,
ENCHANTMENT, INSTANT, LAND, PLANESWALKER, SORCERY). A test that copies one by hand
drifts: a wrong copy broke #813. Import them (`gx-compile` is a dev-dependency of the
crate) and give a card id a name that is not a type word.

Flags `const <TYPE-WORD>...: u8|u16|u32 =` in crates/*/tests and crates/*/benches.
A tools/gate.sh step (`typebits`, hard). Exit 1 on any hit.
"""
import argparse
import re
import sys
from pathlib import Path

WORDS = "ENCHANT|ARTIFACT|CREATURE|LAND|PLANESWALKER|INSTANT|SORCERY|BATTLE|KINDRED"
HAND_COPY = re.compile(rf"^\s*(?:pub(?:\([a-z:]+\))?\s+)?const\s+(?:{WORDS})[A-Z0-9_]*\s*:\s*u(?:8|16|32)\s*=")


def scan(root):
    """Return `path:line: text` for every hand-written type-bit constant under root."""
    hits = []
    for kind in ("tests", "benches"):
        for path in sorted(Path(root).glob(f"crates/*/{kind}/**/*.rs")):
            for n, line in enumerate(path.read_text().splitlines(), 1):
                if HAND_COPY.match(line):
                    hits.append(f"{path.relative_to(root)}:{n}: {line.strip()}")
    return hits


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", default=str(Path(__file__).resolve().parents[2]))
    hits = scan(ap.parse_args(argv).root)
    for h in hits:
        print(f"typebits: {h}")
    if hits:
        print("typebits: import gx_compile::layout::types::* instead of copying the bits;"
              " name a card id with a word that is not a card type")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
