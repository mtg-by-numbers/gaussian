#!/usr/bin/env python3
"""Export a fuzz corpus for an outside runner: decks, explicit seeds, run seed, file list, digests.

    python3 -I tools/xengine/fuzz/export.py export --corpus CORPUS_DIR --out DIR
    python3 -I tools/xengine/fuzz/export.py check --out DIR

Writes decks/pXX/*.txt and *.ids.tsv, seeds.tsv (`pair<TAB>seed`, one line per game), RUN.tsv (run seed,
deck size, pool hash, profile), DIGESTS.tsv (`sha256<TAB>path`, every deck file: the other host regenerates
the decks and compares) and FILES.txt (the only paths the runner may copy; nothing else crosses).
`check` exits 1 for a file in FILES.txt outside the allowed set. The returned counts are read by
`summary.py import`. Design: tools/xengine/README.md ("Fuzzed corpora"), epic #3685 / F7 #3695.
"""
import argparse, hashlib, json, re, shutil, sys, tomllib
from pathlib import Path

ALLOWED = (re.compile(r"decks/p\d+/[ab]-[WUBRGC]+\.(txt|ids\.tsv)"), re.compile(r"(seeds|RUN|DIGESTS)\.tsv"))


def allowed(rel):
    return any(p.fullmatch(rel) for p in ALLOWED)


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def export(corpus, out):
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
    (out / "seeds.tsv").write_text("".join(f"{p['id']}\t{s}\n" for p in toml["pair"] for s in p["seeds"]), encoding="utf-8")
    (out / "RUN.tsv").write_text("".join(f"{k}\t{toml[k]}\n" for k in ("seed", "deck_size", "pool_hash", "profile")), encoding="utf-8")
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
    c = sub.add_parser("check")
    c.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    try:
        if a.cmd == "export":
            print(f"fuzz export: {len(export(a.corpus, a.out))} files")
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
