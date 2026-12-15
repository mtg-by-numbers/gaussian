#!/usr/bin/env python3
"""Headline counts of a fuzz lockstep run: games, identical, exclusions by reason, classes.

    python3 -I tools/xengine/fuzz/summary.py import --counts COUNTS.json --export EXPORT_DIR --into PRIVATE.json [--label L]
    python3 -I tools/xengine/fuzz/summary.py --parity parity-canon-fixed.json [--parity ...] [--corpus CORPUS.json] [--json]

Reads the per-policy documents `parity/lockstep.py run` writes and sums them. Counts only: no card
names, deck names or paths. Design: tools/xengine/README.md ("Fuzzed corpora"), epic #3685 / F5 #3692.
"""
import argparse, json, re, sys
from pathlib import Path

COUNTS_SCHEMA = "fuzz/counts/1"
COUNTS_KEYS = {"schema", "games", "identical", "excluded_by_reason", "classes", "pool_hash", "deck_digests"}
KEY = re.compile(r"[A-Za-z0-9_.:-]{1,64}")
HEX = re.compile(r"[0-9a-f]{64}")


def read_counts(doc):
    """Validate a returned counts document (counts only); ValueError on any other field, e.g. a name."""
    if not isinstance(doc, dict) or set(doc) - COUNTS_KEYS or COUNTS_KEYS - set(doc):
        raise ValueError("counts file keys: " + ", ".join(sorted(set(doc) ^ COUNTS_KEYS if isinstance(doc, dict) else ["not an object"])))
    if doc["schema"] != COUNTS_SCHEMA:
        raise ValueError(f"counts schema {doc['schema']!r}")
    num = lambda v: isinstance(v, int) and not isinstance(v, bool) and v >= 0
    for k in ("games", "identical"):
        if not num(doc[k]):
            raise ValueError(f"{k}: not a count")
    for k in ("excluded_by_reason", "classes"):
        if not isinstance(doc[k], dict) or not all(KEY.fullmatch(a) and num(b) for a, b in doc[k].items()):
            raise ValueError(f"{k}: not a map of key to count")
    if not HEX.fullmatch(str(doc["pool_hash"])) or not isinstance(doc["deck_digests"], dict) or not all(
            re.fullmatch(r"decks/p\d+/[ab]-[WUBRGC]+\.txt", a) and HEX.fullmatch(str(b)) for a, b in doc["deck_digests"].items()):
        raise ValueError("pool_hash or deck_digests malformed")
    if doc["identical"] > doc["games"] or sum(doc["excluded_by_reason"].values()) > doc["games"]:
        raise ValueError("counts exceed games")
    return doc


EDITION_CHECK = ("partner-b",)  # export formats whose rules edition differs from ours: a class is edition drift until read


def import_counts(counts, private, pool_hash, digests, label="import", fmt="sister"):
    """Merge counts into a private summary (`summarize`'s shape) after the pool hash and deck digests match the export.

    A count from a format in EDITION_CHECK also adds each class to `edition_check` (class to count): the first
    differences may be edition drift, not bugs, until someone has read the class."""
    read_counts(counts)
    if counts["pool_hash"] != pool_hash:
        raise ValueError("pool hash differs from the export")
    if counts["deck_digests"] != digests:
        raise ValueError("deck digests differ from the export: the decks were not regenerated identically")
    out = dict(private or summarize([]))
    excluded = sum(counts["excluded_by_reason"].values())
    out["games"] += counts["games"]
    out["compared"] += counts["games"] - excluded
    out["identical"] += counts["identical"]
    for key, src in (("excluded_by_reason", "excluded_by_reason"), ("class_histogram", "classes")):
        out[key] = dict(out[key])
        for k, v in counts[src].items():
            out[key][k] = out[key].get(k, 0) + v
        out[key] = dict(sorted(out[key].items()))
    if fmt in EDITION_CHECK:
        tagged = dict(out.get("edition_check", {}))
        for k, v in counts["classes"].items():
            tagged[k] = tagged.get(k, 0) + v
        out["edition_check"] = dict(sorted(tagged.items()))
    out["by_policy"] = dict(sorted({**out["by_policy"], label: {"games": counts["games"], "identical": counts["identical"]}}.items()))
    return out


def summarize(docs):
    """One document over every policy: games, compared, identical, excluded_by_reason, class_histogram, by_policy."""
    out = {"games": 0, "compared": 0, "identical": 0, "excluded_by_reason": {}, "class_histogram": {}, "by_policy": {}}
    for d in docs:
        a = d["all"]
        out["games"] += d["games"]
        out["compared"] += a["games_compared"]
        out["identical"] += a["identical"]
        for key in ("excluded_by_reason", "class_histogram"):
            for k, v in a[key].items():
                out[key][k] = out[key].get(k, 0) + v
        out["by_policy"][d["policy"]] = {"games": d["games"], "identical": a["identical"]}
    for key in ("excluded_by_reason", "class_histogram", "by_policy"):
        out[key] = dict(sorted(out[key].items()))
    return out


def headline(s, corpus=None):
    pct = f"{100.0 * s['identical'] / s['games']:.1f}%" if s["games"] else "n/a"
    parts = [f"{s['games']} games, {s['identical']} identical ({pct})", f"compared {s['compared']}"]
    parts.append("excluded " + (", ".join(f"{k} {v}" for k, v in s["excluded_by_reason"].items()) or "none"))
    parts.append("classes " + (", ".join(f"{k} {v}" for k, v in s["class_histogram"].items()) or "none"))
    if s.get("edition_check"):
        parts.append("edition-check " + ", ".join(f"{k} {v}" for k, v in s["edition_check"].items()))
    pre = ""
    if corpus:
        pre = f"{corpus['name']} ({corpus['pairs']} pairs, deck size {corpus['deck_size']}): "
    return pre + "; ".join(parts)


def import_main(argv):
    ap = argparse.ArgumentParser(prog="summary.py import")
    ap.add_argument("--counts", required=True)
    ap.add_argument("--export", required=True, help="the export directory (RUN.tsv, DIGESTS.tsv)")
    ap.add_argument("--into", required=True, help="private summary json, created when absent")
    ap.add_argument("--label", help="by_policy row; default: the export format")
    a = ap.parse_args(argv)
    try:
        ex = Path(a.export)
        run = dict(l.split("\t") for l in (ex / "RUN.tsv").read_text(encoding="utf-8").splitlines())
        pool_hash, fmt = run["pool_hash"], run.get("format", "sister")
        digests = {p: h for h, p in (l.split("\t") for l in (ex / "DIGESTS.tsv").read_text(encoding="utf-8").splitlines()) if p.endswith(".txt")}
        into = Path(a.into)
        merged = import_counts(json.load(open(a.counts, encoding="utf-8")), json.load(open(into, encoding="utf-8")) if into.exists() else None,
                               pool_hash, digests, a.label or ("import" if fmt == "sister" else fmt), fmt)
    except (OSError, ValueError, KeyError, TypeError) as err:
        print(f"fuzz summary import: {err}", file=sys.stderr)
        return 1
    into.write_text(json.dumps(merged, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print(headline(merged))
    return 0


def main(argv=None):
    if (argv if argv is not None else sys.argv[1:])[:1] == ["import"]:
        return import_main((argv if argv is not None else sys.argv[1:])[1:])
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--parity", action="append", required=True)
    ap.add_argument("--corpus")
    ap.add_argument("--json", action="store_true")
    a = ap.parse_args(argv)
    try:
        docs = [json.load(open(p, encoding="utf-8")) for p in a.parity]
        corpus = json.load(open(a.corpus, encoding="utf-8")) if a.corpus else None
        s = summarize(docs)
    except (OSError, ValueError, KeyError, TypeError) as err:
        print(f"fuzz summary: {err}", file=sys.stderr)
        return 1
    print(json.dumps(s, indent=2, sort_keys=True) if a.json else headline(s, corpus))
    return 0


if __name__ == "__main__":
    sys.exit(main())
