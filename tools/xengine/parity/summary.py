#!/usr/bin/env python3
"""Counts-only summary of parity runs: docs/hld/spec/parity-latest.json (#2941).

The standing lockstep run (#2909) calls this over `parity.py compare`'s JSON, one file per policy,
and uploads the result through the pins patch path. The evidence report
(tools/analytics/evidence.py) reads the file and states its date. Counts only: no card names, deck
names or paths.

  python3 -I tools/xengine/parity/summary.py --parity parity-fixed.json [--parity parity-heuristic.json ...]
        --commit SHA --date ISO --out docs/hld/spec/parity-latest.json [--policy NAME]

A `--parity` argument is FILE or NAME=FILE; without NAME the policy is `canon-X` for a file called
`parity-X.json`, else the file's stem. The `all` block is the policy the report uses: `--policy NAME`,
else the first one given.

  {"schema": 1, "date", "commit", "engines": [...],
   "policies": {"canon-fixed": {"compared", "identical", "excluded", "left_out_payable"}, ...},
   "all": {"games_compared", "identical", "games_excluded", "left_out_payable"}}

`left_out_payable` (#6035) is the number of diverged games whose first divergence has an `N ... 1` record at its
own decision: the glue left a play out of the list that a copy of the engine's game could pay. It is its own count,
never folded into a class; it is present when the compare doc carries it.
"""
import argparse
import json
import os
import sys

SCHEMA = 1


def counts(doc):
    """(compared, identical, excluded) from a `compare` doc's all-engines tally, or None."""
    a = (doc or {}).get("all")
    if not isinstance(a, dict):
        return None
    got = tuple(a.get(k) for k in ("games_compared", "identical", "games_excluded"))
    if any(type(v) is not int or v < 0 for v in got) or got[1] > got[0]:
        return None
    return got


def policy_name(path):
    stem = os.path.splitext(os.path.basename(path))[0]
    return "canon-" + stem[len("parity-"):] if stem.startswith("parity-") and len(stem) > 7 else stem


def summarize(inputs, commit, date, policy=None):
    """The summary of `inputs`, [(policy, compare doc)], or raises ValueError naming the bad input."""
    if not inputs:
        raise ValueError("no parity input")
    policies, engines = {}, []
    for name, doc in inputs:
        got = counts(doc)
        if got is None:
            raise ValueError(f"{name}: no all-engines counts")
        if name in policies:
            raise ValueError(f"{name}: given twice")
        policies[name] = dict(zip(("compared", "identical", "excluded"), got))
        left = doc["all"].get("left_out_payable_at_divergence")
        if type(left) is int and left >= 0:
            policies[name]["left_out_payable"] = left
        engines += [e for e in (doc.get("engines") or []) if isinstance(e, str) and e not in engines]
    pick = policy or inputs[0][0]
    if pick not in policies:
        raise ValueError(f"--policy {pick}: not among {sorted(policies)}")
    p = policies[pick]
    out = {"games_compared": p["compared"], "identical": p["identical"], "games_excluded": p["excluded"]}
    if "left_out_payable" in p:
        out["left_out_payable"] = p["left_out_payable"]
    return {"schema": SCHEMA, "date": date, "commit": commit, "engines": engines, "policies": policies, "all": out}


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--parity", action="append", default=[], help="parity.py compare JSON: FILE or NAME=FILE")
    ap.add_argument("--commit", required=True)
    ap.add_argument("--date", required=True)
    ap.add_argument("--policy")
    ap.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    inputs = []
    for spec in a.parity:
        name, sep, path = spec.partition("=")
        if not sep or os.sep in name:
            name, path = policy_name(spec), spec
        try:
            with open(path, encoding="utf-8") as f:
                inputs.append((name, json.load(f)))
        except (OSError, ValueError) as err:
            print(f"parity summary: cannot read {path}: {err}")
            return 1
    try:
        doc = summarize(inputs, a.commit, a.date, a.policy)
    except ValueError as err:
        print(f"parity summary: {err}")
        return 1
    os.makedirs(os.path.dirname(os.path.abspath(a.out)), exist_ok=True)
    with open(a.out, "w", encoding="utf-8") as f:
        f.write(json.dumps(doc, indent=1, sort_keys=True) + "\n")
    print(f"parity summary: {doc['all']['games_compared']} compared, wrote {a.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
