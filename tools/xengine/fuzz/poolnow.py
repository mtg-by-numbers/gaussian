#!/usr/bin/env python3
"""The card pool of the build in use, derived anew from the two engines' answers (#5105).

    python3 -I tools/xengine/fuzz/poolnow.py build --facts FACTS.tsv --check CHECK.tsv --build SHA --out DIR
    python3 -I tools/xengine/fuzz/poolnow.py check --pool DIR --build SHA

`FACTS.tsv` is gaussian's answer (`xengine --list-cards --facts-table`: the cards it compiles, one row each);
`CHECK.tsv` is the other engine's answer to those cards, one `all<TAB>name<TAB>...` row per card it refuses.
Nothing of an older pool is read: a card either engine takes since the last build enters, one either engine lost
leaves. `build` writes `ids.txt` and `STAMP.json` (the build, the counts and the hash of `ids.txt`; counts and
hashes only, never a card name) and prints the build and the count. `check` exits 1 for a pool whose stamp is not
the build in use ("old"), whose `ids.txt` is not the stamped one, or that has no stamp. A run that reads a pool
calls `check` first. Design: tools/xengine/README.md ("The pool of the build in use").
"""
import argparse, hashlib, json, os, sys
from pathlib import Path

SCHEMA = "xengine/pool-now/1"
TYPE_LAND = 1 << 8  # fuzzdeck.py TYPE_LAND


def derive(facts_text, check_text, allow_empty_refusals=False):
    """The pool of one build: ids of the cards both engines take, one face, castable or a land."""
    rows = [ln.split("\t") for ln in facts_text.splitlines() if ln.strip()]
    if len(rows) < 2:
        raise ValueError("no facts: gaussian listed no cards")
    h = {k: i for i, k in enumerate(rows[0])}
    for col in ("oracle_id", "name", "faces", "no_cost", "types"):
        if col not in h:
            raise ValueError(f"facts have no {col} column")
    rows = rows[1:]
    refused = {r[1] for r in (ln.split("\t") for ln in check_text.splitlines()) if len(r) > 2 and r[0] == "all"}
    if not refused and not allow_empty_refusals:
        raise ValueError("the other engine refused no card: it did not answer")
    both = [r for r in rows if r[h["name"]] not in refused]
    one = [r for r in both if r[h["faces"]] == "1"]  # the lockstep decks hold one-face cards only (measured again in #5105 part 2)
    ids = sorted({r[h["oracle_id"]] for r in one if r[h["no_cost"]] == "0" or int(r[h["types"]]) & TYPE_LAND})
    return {"ids": ids, "cards": len(rows), "refused": len(refused), "common": len(both),
            "two_face": len(both) - len(one), "pool": len(ids)}


def ids_hash(ids):
    return hashlib.sha256("".join(f"{i}\n" for i in ids).encode()).hexdigest()


def _write(path, text):
    tmp = Path(f"{path}.new")
    tmp.write_text(text)
    os.replace(tmp, path)


def unsupported_label(count, asked_on, in_use):
    """The words of a report that says "Z unsupported": the build it was asked on, marked old when not the build in use."""
    old = "" if asked_on == in_use else f", old: build in use {in_use}"
    return f"{count} unsupported (build {asked_on}{old})"


def check(pool, build):
    """None when the pool is the build's, else the reason it is refused."""
    stamp_path, ids_path = Path(pool) / "STAMP.json", Path(pool) / "ids.txt"
    if not stamp_path.is_file() or not ids_path.is_file():
        return f"pool {pool} has no stamp: derive it with `poolnow.py build`"
    stamp = json.loads(stamp_path.read_text())
    if stamp.get("build") != build:
        return f"pool is old: made on build {stamp.get('build')}, build in use {build}"
    if ids_hash(ids_path.read_text().split()) != stamp.get("ids_sha256"):
        return f"pool ids.txt does not match its stamp (hash differs; stamped build {build})"
    return None


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    b = sub.add_parser("build")
    for flag in ("--facts", "--check", "--build", "--out"):
        b.add_argument(flag, required=True)
    c = sub.add_parser("check")
    for flag in ("--pool", "--build"):
        c.add_argument(flag, required=True)
    a = ap.parse_args(argv)
    try:
        if a.cmd == "build":
            r = derive(Path(a.facts).read_text(), Path(a.check).read_text())
            out = Path(a.out)
            out.mkdir(parents=True, exist_ok=True)
            stamp = {"schema": SCHEMA, "build": a.build, "ids_sha256": ids_hash(r["ids"]),
                     **{k: r[k] for k in ("cards", "refused", "common", "two_face", "pool")}}
            _write(out / "ids.txt", "".join(f"{i}\n" for i in r["ids"]))
            _write(out / "STAMP.json", json.dumps(stamp, indent=2, sort_keys=True) + "\n")
            print(f"pool now: build {a.build}: {r['cards']} cards compile, {r['common']} common ({r['refused']} refused), "
                  f"{r['two_face']} with two faces left out, pool {r['pool']}")
        else:
            why = check(a.pool, a.build)
            if why:
                print(f"pool check: {why}", file=sys.stderr)
                return 1
            stamp = json.loads((Path(a.pool) / "STAMP.json").read_text())
            print(f"pool check: build {a.build}, pool {stamp['pool']}")
    except (OSError, ValueError, json.JSONDecodeError) as err:
        print(f"pool {a.cmd}: {err}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
