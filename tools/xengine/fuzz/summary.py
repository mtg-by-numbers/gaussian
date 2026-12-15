#!/usr/bin/env python3
"""Headline counts of a fuzz lockstep run: games, identical, exclusions by reason, classes.

    python3 -I tools/xengine/fuzz/summary.py --parity parity-canon-fixed.json [--parity ...] [--corpus CORPUS.json] [--json]

Reads the per-policy documents `parity/lockstep.py run` writes and sums them. Counts only: no card
names, deck names or paths. Design: tools/xengine/README.md ("Fuzzed corpora"), epic #3685 / F5 #3692.
"""
import argparse, json, sys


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
    pre = ""
    if corpus:
        pre = f"{corpus['name']} ({corpus['pairs']} pairs, deck size {corpus['deck_size']}): "
    return pre + "; ".join(parts)


def main(argv=None):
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
