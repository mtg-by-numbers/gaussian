#!/usr/bin/env python3
"""Export a fuzz corpus for an outside runner: decks, explicit seeds, run seed, file list, digests.

    python3 -I tools/xengine/fuzz/export.py export --corpus CORPUS_DIR --out DIR
    python3 -I tools/xengine/fuzz/export.py export --corpus CORPUS_DIR --out DIR --format partner-b --start start.jsonl
    python3 -I tools/xengine/fuzz/export.py check --out DIR

Writes decks/pXX/*.txt and *.ids.tsv, seeds.tsv (`pair<TAB>seed`, one line per game), RUN.tsv (run seed,
deck size, pool hash, profile), DIGESTS.tsv (`sha256<TAB>path`, every deck file: the other host regenerates
the decks and compares) and FILES.txt (the only paths the runner may copy; nothing else crosses).
Format `partner-b` (needs `--start`, the `start.jsonl` that `xengine --deal ordered --start-out` wrote for
this corpus) adds decks/pXX/*.order.tsv (`index<TAB>oracle id`, every card in the order the ordered deal
deals it) and start.jsonl, after checking that the start file fits the corpus: the seeds in `seeds.tsv`
order (a start line carries the game seed `xengine` dealt from, `game_seed(NUMBERED, n)` of the listed number `n`,
docs/seeding.md), decks of the pair, every deck index once, hand and library in deal order. RUN.tsv gets `format`.
`check` exits 1 for a file in FILES.txt outside the allowed set. The returned counts are read by
`summary.py import`. Design: tools/xengine/README.md ("Fuzzed corpora"), epic #3685 / F7 #3695.
"""
import argparse, hashlib, json, re, shutil, sys, tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import seed  # noqa: E402

ALLOWED = (re.compile(r"decks/p\d+/[ab]-[WUBRGC]+\.(txt|ids\.tsv|order\.tsv)"),
           re.compile(r"(seeds|RUN|DIGESTS)\.tsv"), re.compile(r"start\.jsonl"))
FORMATS = ("sister", "partner-b")


def allowed(rel):
    return any(p.fullmatch(rel) for p in ALLOWED)


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def order_rows(ids_tsv):
    """`index<TAB>oracle id` for each card of an ids.tsv (`count<TAB>id<TAB>zone` lines, main only), in file order."""
    ids = []
    for line in ids_tsv.read_text(encoding="utf-8").splitlines():
        n, oid, zone = line.split("\t")
        if zone != "main" or not n.isdigit() or not oid:
            raise ValueError(f"{ids_tsv.name}: not a main-deck line: {line!r}")
        ids += [oid] * int(n)
    return "".join(f"{i}\t{oid}\n" for i, oid in enumerate(ids)), len(ids)


def check_start(text, toml, sizes):
    """Raises ValueError unless the start file is the ordered deal of this corpus (`sizes`: (pair, deck file) -> cards)."""
    games = [(p["id"], s) for p in toml["pair"] for s in p["seeds"]]
    rows = [json.loads(l) for l in text.splitlines() if l.strip()]
    if len(rows) != len(games):
        raise ValueError(f"start file has {len(rows)} games, the corpus {len(games)}")
    for g, (row, (pid, number)) in enumerate(zip(rows, games)):
        dealt = seed.game_seed(seed.NUMBERED, number)
        if row.get("game") != g or row.get("seed") != dealt or len(row.get("seats", [])) != 2:
            raise ValueError(f"start game {g}: not game {g} of number {number} (seed {dealt}) with two seats")
        for s in row["seats"]:
            n = sizes.get((pid, s.get("deck")))
            if n is None:
                raise ValueError(f"start game {g}: deck {s.get('deck')!r} is not a deck of {pid}")
            if s["commanders"] or s["hand"] + s["library"] != list(range(n)):
                raise ValueError(f"start game {g}: deck {s['deck']}: not an ordered deal of its {n} cards")


def export(corpus, out, fmt="sister", start=None):
    if fmt not in FORMATS or (fmt == "partner-b") != (start is not None):
        raise ValueError("format partner-b needs --start FILE, and only it takes one" if fmt in FORMATS else f"unknown format {fmt!r}")
    corpus, out = Path(corpus), Path(out)
    toml = tomllib.loads((corpus / "corpus.toml").read_text(encoding="utf-8"))
    files = []
    for src in sorted((corpus / "decks").glob("p*/*")):
        rel = f"decks/{src.parent.name}/{src.name}"
        if not allowed(rel):
            raise ValueError(f"not an exportable file: {rel}")
        (out / rel).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(src, out / rel)
        files.append(rel)
    if not files:
        raise ValueError("corpus has no decks")
    if fmt == "partner-b":
        sizes = {}
        for rel in [f for f in files if f.endswith(".ids.tsv")]:
            body, n = order_rows(out / rel)
            files.append(rel.replace(".ids.tsv", ".order.tsv"))
            (out / files[-1]).write_text(body, encoding="utf-8")
            _, pair, name = rel.split("/")
            sizes[(pair, name.replace(".ids.tsv", ".txt"))] = n
        text = Path(start).read_text(encoding="utf-8")
        check_start(text, toml, sizes)
        (out / "start.jsonl").write_text(text, encoding="utf-8")
        files.append("start.jsonl")
    (out / "seeds.tsv").write_text("".join(f"{p['id']}\t{s}\n" for p in toml["pair"] for s in p["seeds"]), encoding="utf-8")
    (out / "RUN.tsv").write_text("".join(f"{k}\t{toml[k]}\n" for k in ("seed", "deck_size", "pool_hash", "profile"))
                                     + (f"format\t{fmt}\n" if fmt != "sister" else ""), encoding="utf-8")
    (out / "DIGESTS.tsv").write_text("".join(f"{sha256(out / f)}\t{f}\n" for f in files), encoding="utf-8")
    files += ["seeds.tsv", "RUN.tsv", "DIGESTS.tsv"]
    (out / "FILES.txt").write_text("".join(f + "\n" for f in sorted(files)), encoding="utf-8")
    return sorted(files)


def check(out):
    """Paths of FILES.txt that are not allowed, or missing on disk."""
    listed = (Path(out) / "FILES.txt").read_text(encoding="utf-8").split()
    return [f for f in listed if not allowed(f) or not (Path(out) / f).is_file()]


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    e = sub.add_parser("export")
    e.add_argument("--corpus", required=True)
    e.add_argument("--out", required=True)
    e.add_argument("--format", default="sister", choices=FORMATS)
    e.add_argument("--start", help="start.jsonl of the ordered deal (partner-b)")
    c = sub.add_parser("check")
    c.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    try:
        if a.cmd == "export":
            print(f"fuzz export: {len(export(a.corpus, a.out, a.format, a.start))} files")
            return 0
        bad = check(a.out)
    except (OSError, ValueError, KeyError, tomllib.TOMLDecodeError) as err:
        print(f"fuzz export: {err}", file=sys.stderr)
        return 1
    for f in bad:
        print(f"fuzz export: refused {f}", file=sys.stderr)
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
