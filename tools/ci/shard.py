"""Split a gate group into K jobs that are disjoint and together cover the group.

    python3 tools/ci/shard.py test I/K [--only PATTERNFILE]   Bazel patterns of test shard I of K
    python3 tools/ci/shard.py bench J/B                       gated bench rows of shard J, comma-separated
    python3 tools/ci/shard.py bench-matrix [B]                the pins bot's matrix (JSON), B default 48
    python3 tools/ci/shard.py bench-all J/B                   every baseline row of shard J, comma-separated

`test`: a crate with a `tests/` directory or a BUILD.bazel is weighed by its count of `tests/*.rs`
files plus the seconds its slow tests ran in recorded merge-group shards (tools/ci/shard-cost.json),
sorted heaviest first (name breaks ties) and dealt heaviest first to the lightest shard so far (the
lowest number breaks ties). Shards 2..K
print `//crates/<dir>/...` for their crates. Shard 1 prints `//...` and then `-//crates/<dir>/...`
for every crate dealt elsewhere, so what lies outside `crates/` is always in shard 1 and the union
is `//...` by construction. K=1 prints `//...` alone.

A crate in SPLIT (gx-bench: its tests are half of all test time) is dealt by test target, not whole:
`bazelisk query 'tests(//crates/gx-bench:all)'` lists them, each is weighed by its recorded seconds
("target" in shard-cost.json, by label) or, when none is recorded, an equal share of the crate's
weight, and each goes to exactly one shard as `//crates/gx-bench:<name>`; shard 1 prints
`-//crates/gx-bench:<name>` for the ones dealt elsewhere. A target the file does not know still runs,
since the list comes from the query. When the query fails the job fails (exit 1): a shard that dealt the
crate whole would disagree with the others.

`--only FILE` keeps only the crates named in the patterns scope.py printed (`//...` means all): a
shard that is left with nothing prints nothing. A pattern that names no crate here goes to shard 1.

`bench`: the gated rows in the order tools/bench/regress.py reads them, each weighed by its recorded
Callgrind seconds (shard-cost.json; 1 when not listed) and dealt the same way, in regress.py's order
within a shard. The rows of one shard run in parallel, so the heaviest row is best alone.

`bench-all`: every row of the baseline's results (the pins workflow measures them all, to rewrite the
baseline), dealt the same way, with any gated row the baseline lacks, then any other row run.py ROWS lists and the baseline lacks, last.
"""
import argparse
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, "tools", "bench"))
COST = os.path.join(HERE, "shard-cost.json")
SPLIT = ("crates/gx-bench",)


def load_cost(path=COST):
    """{"test": {crate name: seconds}, "target": {label: seconds}, "bench": {row: seconds}} from the recorded cost file; empty when absent."""
    try:
        with open(path) as fh:
            doc = json.load(fh)
    except FileNotFoundError:
        return {"test": {}, "target": {}, "bench": {}}
    return {k: dict(doc.get(k) or {}) for k in ("test", "target", "bench")}


def parse_spec(spec):
    """`I/K` -> (I, K), 1 <= I <= K; ValueError otherwise."""
    m = re.fullmatch(r"(\d+)/(\d+)", spec or "")
    if not m:
        raise ValueError(f"{spec!r} is not I/K")
    i, k = int(m.group(1)), int(m.group(2))
    if not 1 <= i <= k:
        raise ValueError(f"{spec!r}: need 1 <= I <= K")
    return i, k


def crate_weights(root=ROOT, seconds=None):
    """[(directory, weight)]: each crates/* with a tests/ directory or a BUILD.bazel, weighed by tests/*.rs
    plus `seconds` (crate name -> recorded seconds of its slow tests)."""
    seconds = seconds or {}
    out = []
    base = os.path.join(root, "crates")
    for name in sorted(os.listdir(base)) if os.path.isdir(base) else []:
        d = os.path.join(base, name)
        tests = os.path.join(d, "tests")
        if not (os.path.isdir(tests) or os.path.isfile(os.path.join(d, "BUILD.bazel"))):
            continue
        n = 0
        if os.path.isdir(tests):
            n = sum(1 for f in os.listdir(tests) if f.endswith(".rs") and os.path.isfile(os.path.join(tests, f)))
        out.append(("crates/" + name, n + seconds.get(name, 0)))
    return out


def deal(weights, k):
    """[[dirs of shard 1], [dirs of shard 2], ...]: heaviest first (name breaks ties), each to the
    lightest shard so far (the lowest number breaks ties)."""
    order = sorted(weights, key=lambda w: (-w[1], w[0]))
    shards, load = [[] for _ in range(k)], [0] * k
    for d, w in order:
        i = min(range(k), key=lambda j: (load[j], j))
        shards[i].append(d)
        load[i] += w
    return [sorted(s) for s in shards]


def list_targets(crate, root=ROOT):
    """Labels of the test targets of `crate` (`crates/<dir>`), sorted. RuntimeError when the query fails: every
    shard must deal the same list, so one that dealt the crate whole would run its tests twice or never."""
    cmd = [os.path.join(root, ".bin", "bazelisk"), "query", "--output=label", "tests(//%s:all)" % crate]
    try:
        res = subprocess.run(cmd, cwd=root, capture_output=True, text=True, timeout=240)
    except (OSError, subprocess.TimeoutExpired) as e:
        raise RuntimeError("cannot list the test targets of %s: %s" % (crate, e))
    if res.returncode != 0:
        raise RuntimeError("cannot list the test targets of %s: %s" % (crate, res.stderr.strip()[-300:]))
    return sorted({ln.strip() for ln in res.stdout.splitlines() if ln.strip().startswith("//")})


def split_weights(weights, split, seconds=None):
    """`weights` with each crate in `split` ({dir: [labels]}) replaced by one item per label: its recorded
    seconds (`seconds`, by label), else an equal share of the crate's weight (at least 1)."""
    seconds = seconds or {}
    out = []
    for d, w in weights:
        labels = split.get(d) or []
        if not labels:
            out.append((d, w))
            continue
        out += [(t, seconds.get(t, max(1, w / len(labels)))) for t in labels]
    return out


def pattern(item):
    """Bazel pattern of a dealt item: a crate directory or a target label."""
    return item if item.startswith("//") else "//%s/..." % item


def parent(item):
    """The crate directory of a dealt item."""
    return item[2:].split(":")[0] if item.startswith("//") else item


def test_patterns(weights, i, k, only=None, split=None, seconds=None):
    """Bazel patterns of test shard `i` of `k`; `only` is a set of patterns (or None for all);
    `split` is {crate dir: [target labels]} for the crates dealt by target."""
    items = split_weights(weights, split or {}, seconds)
    shards = deal(items, k)
    known = {pattern(d) for d, _ in weights}
    mine = shards[i - 1]
    if only is None or "//..." in only:
        if i == 1:
            return ["//..."] + ["-" + pattern(d) for j, s in enumerate(shards) if j != 0 for d in s]
        return [pattern(d) for d in mine]
    out = [pattern(d) for d in mine if pattern(parent(d)) in only]
    if i == 1:
        out += sorted(p for p in only if p not in known)
    return out


def bench_rows(j, b):
    import regress  # noqa: E402  (tools/bench)
    with open(regress.BASELINE) as fh:
        rows = regress.gate_config(json.load(fh), regress.load_gate_rows(regress.GATE_ROWS))[2]
    return deal_rows_by_cost(rows, j, b, load_cost()["bench"])


def deal_rows_by_cost(rows, j, b, seconds):
    """Rows of shard `j` of `b`, dealt by cost (`seconds`, 1 when not listed), in `rows` order."""
    order = {r: n for n, r in enumerate(rows)}
    mine = set(deal([(r, seconds.get(r, 1)) for r in rows], b)[j - 1])
    return sorted(mine, key=order.get)


def all_rows(doc, extra=()):
    """Every `bench@seats` of a baseline's results in order, then the gated rows (`extra` too) it lacks,
    then every row the bench measures (run.py ROWS) that is still missing: a new report-only row has to be
    measured once to enter the baseline."""
    import regress  # noqa: E402  (tools/bench)
    import run  # noqa: E402  (tools/bench)
    rows = [f"{r['bench']}@{r['seats']}" for r in doc.get("results", [])]
    rows += [k for k in regress.gate_config(doc, extra)[2] if k not in rows]
    return rows + [k for k in (f"{n}@{s}" for n, s in run.ROWS) if k not in rows]


def bench_all_rows(j, b):
    import regress  # noqa: E402  (tools/bench)
    with open(regress.BASELINE) as fh:
        rows = all_rows(json.load(fh), regress.load_gate_rows(regress.GATE_ROWS))
    return deal_rows(rows, j, b)


def deal_rows(rows, j, b):
    return [r for n, r in enumerate(rows) if n % b == j - 1]


BENCH_SHARDS_DEFAULT = 48
BENCH_SHARDS_MAX = 96


def bench_matrix(value=None):
    """JSON list of "J/B" shard specs for the pins bot; B is `value` (the GX_PINS_BENCH_SHARDS variable),
    48 when unset or not a number, kept within 1..96."""
    try:
        b = int(str(value or "").strip() or BENCH_SHARDS_DEFAULT)
    except ValueError:
        b = BENCH_SHARDS_DEFAULT
    b = max(1, min(BENCH_SHARDS_MAX, b))
    return json.dumps([f"{j}/{b}" for j in range(1, b + 1)])


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="group", required=True)
    t = sub.add_parser("test")
    t.add_argument("shard", help="I/K")
    t.add_argument("--only", help="file of Bazel patterns, one per line (scope.py --bazel-tests)")
    t.add_argument("--root", default=ROOT, help=argparse.SUPPRESS)
    bn = sub.add_parser("bench")
    bn.add_argument("shard", help="J/B")
    ba = sub.add_parser("bench-all")
    ba.add_argument("shard", help="J/B")
    bm = sub.add_parser("bench-matrix")
    bm.add_argument("count", nargs="?", default="", help="shard count (default 48)")
    a = ap.parse_args(argv)
    if a.group == "bench-matrix":
        print(bench_matrix(a.count))
        return 0
    try:
        i, k = parse_spec(a.shard)
    except ValueError as e:
        ap.error(str(e))
    if a.group == "test":
        only = None
        if a.only:
            with open(a.only) as fh:
                only = {ln.strip() for ln in fh if ln.strip()}
        cost = load_cost()
        weights = crate_weights(a.root, cost["test"])
        try:
            split = {d: list_targets(d, a.root) for d, _ in weights if d in SPLIT} if k > 1 else {}
        except RuntimeError as e:
            print("shard: %s" % e, file=sys.stderr)
            return 1
        for ln in test_patterns(weights, i, k, only, split, cost["target"]):
            print(ln)
    elif a.group == "bench-all":
        print(",".join(bench_all_rows(i, k)))
    else:
        print(",".join(bench_rows(i, k)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
