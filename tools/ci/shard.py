"""Split a gate group into K jobs that are disjoint and together cover the group.

    python3 tools/ci/shard.py test I/K [--only PATTERNFILE]   Bazel patterns of test shard I of K
    python3 tools/ci/shard.py test I/K --main                 the same, and the shard's part of MAIN_ONLY
    python3 tools/ci/shard.py record FILE...                  seconds per test target into shard-cost.json
    python3 tools/ci/shard.py bench J/B                       gated bench rows of shard J, comma-separated
    python3 tools/ci/shard.py bench-matrix [B]                the pins bot's matrix (JSON), B default from the recorded cost
    python3 tools/ci/shard.py bench-all J/B                   every baseline row of shard J, comma-separated

`test`: a crate with a `tests/` directory or a BUILD.bazel is weighed by its count of `tests/*.rs`
files plus the seconds its slow tests ran in recorded merge-group shards (tools/ci/shard-cost.json),
sorted heaviest first (name breaks ties) and dealt heaviest first to the lightest shard so far (the
lowest number breaks ties). Shards 2..K
print `//crates/<dir>/...` for their crates. Shard 1 prints `//...` and then `-//crates/<dir>/...`
for every crate dealt elsewhere, so what lies outside `crates/` is always in shard 1 and the union
is `//...` by construction. K=1 prints `//...` alone.

A crate heavier than a fair share (all weights / K) is dealt by its test TARGETS instead, as `bazel query` lists
them (manual ones left out), each weighed by its recorded seconds ("targets" in the cost file; one not recorded
gets the crate's median). Shard 1 takes `//...` minus what is dealt elsewhere, so a target or a crate nobody
listed still runs there. With `--only`, the first shard that has a test of a split crate prints the crate's
`//...` pattern less its targets dealt elsewhere, so its programs are built too. A query that fails ends the script with an error: a shard that guessed could leave
tests out. Every shard of a run asks the same commit, so all see one list.

`record`: reads Build Event Protocol files (`.spike/bazel-test.bep.json` of a gate run, exact durations, cached
results keep theirs) and job logs (`gh api repos/OWNER/REPO/actions/jobs/ID/logs`: the longest time a progress
line showed a test running, a lower bound). Each target named takes the largest of its values here, and its crate's
"test" entry becomes the sum over its recorded targets. Targets not named keep their number.

`--only FILE` keeps only the crates named in the patterns scope.py printed (`//...` means all): a
shard that is left with nothing prints nothing. A pattern that names no crate here goes to shard 1.

`--main` (the full run on main, never a pull request) adds the targets of MAIN_ONLY, which are tagged `manual` so
that no `//...` runs them: one each, from the last shard down, since shard 1 also carries what lies outside crates/.

`bench-all` leaves out the rows the baseline marks `waiting` (the @8 rows the bench skips: they measure nothing);
shard 1 carries them so the merge still sees every row. The default shard count is `bench_default_shards()`.

`bench`: the gated rows in the order tools/bench/regress.py reads them, each weighed by its recorded
Callgrind seconds (shard-cost.json; a row not listed is an error) and dealt the same way, in regress.py's order
within a shard. The rows of one shard run in parallel, so the heaviest row is best alone.

`bench-all`: every row of the baseline's results (the pins workflow measures them all, to rewrite the
baseline), the rows kept from an older run (`measured_at`, tools/bench/merge.py) first, with any gated row the
baseline lacks, then any other row run.py ROWS lists and the baseline lacks, last; dealt by recorded cost like
`bench`, in that order within a shard. A row with no recorded cost is an error (`MissingCost`, exit 1): position
dealing once put two heavy rows in one job that ran out of its 540 s.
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
# Tests too long for a pull request, one Bazel target each: the payment check's full deal and the card
# proof's (docs/hld/16-scenarios.md, "The payment check" and "Proof templates").
MAIN_ONLY = ["//crates/gx-scenario:payment_truth_" + s for s in "abcd"]
MAIN_ONLY += ["//crates/gx-scenario:proof_" + s for s in "abcdefghijklmnop"]
# The weight of a target of a split crate none of whose targets is recorded.
UNRECORDED = 30


def load_cost(path=COST):
    """{"test": {crate name: seconds}, "targets": {label: seconds}, "bench": {row: seconds}} from the recorded
    cost file; empty when absent."""
    try:
        with open(path) as fh:
            doc = json.load(fh)
    except FileNotFoundError:
        return {"test": {}, "targets": {}, "bench": {}}
    return {k: dict(doc.get(k) or {}) for k in ("test", "targets", "bench")}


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


def heavy_crates(weights, k):
    """The directories heavier than a fair share of `k` shards."""
    total = sum(w for _, w in weights)
    return [d for d, w in weights if k > 1 and w * k > total]


def query_targets(root, dirs):
    """{directory: [test target labels]} of `dirs` from `bazel query`, manual targets left out."""
    scope = "set(%s)" % " ".join("//%s/..." % d for d in dirs)
    tool = os.path.join(root, ".bin", "bazelisk")
    args = [tool if os.path.exists(tool) else "bazelisk", "query"]
    data = os.path.join(root, ".cards", "oracle-grammar")
    if os.path.isdir(data):
        args.append("--repo_env=GX_ORACLE_DIR=" + os.path.realpath(data))
    args.append('tests(%s) except attr("tags", "manual", %s)' % (scope, scope))
    out = subprocess.run(args, cwd=root, check=True, stdout=subprocess.PIPE, text=True).stdout
    found = {d: [] for d in dirs}
    for label in sorted(set(out.split())):
        d = label[2:].split(":")[0]
        found["/".join(d.split("/")[:2])].append(label)
    return found


def units(weights, targets, seconds):
    """What is dealt: a whole crate (its directory), or each target label of a crate in `targets`."""
    out = []
    for d, w in weights:
        labels = targets.get(d)
        if not labels:
            out.append((d, w))
            continue
        known = sorted(seconds[x] for x in labels if x in seconds)
        default = known[len(known) // 2] if known else UNRECORDED
        out += [(x, seconds.get(x, default) + 1) for x in labels]
    return out


def test_patterns(weights, i, k, only=None, targets=None, seconds=None):
    """Bazel patterns of test shard `i` of `k`; `only` is a set of crate patterns (or None for all), `targets`
    the test targets of the crates to deal by target ({directory: [labels]})."""
    shards = deal(units(weights, targets or {}, seconds or {}), k)
    pat = lambda u: u if u.startswith("//") else "//%s/..." % u  # noqa: E731
    # A label's crate is its first two path parts: a package below `crates/x` belongs to `crates/x`.
    crate = lambda u: "//%s/..." % "/".join(u[2:].split(":")[0].split("/")[:2]) if u.startswith("//") else pat(u)  # noqa: E731
    known = {"//%s/..." % d for d, _ in weights}
    mine = shards[i - 1]
    if only is None or "//..." in only:
        if i == 1:
            return ["//..."] + ["-" + pat(u) for j, s in enumerate(shards) if j != 0 for u in s]
        return [pat(u) for u in mine]
    out, minus = [pat(u) for u in mine if crate(u) in only], []
    for p in sorted("//%s/..." % d for d, labels in (targets or {}).items() if labels):
        # The first shard with a test of a split crate takes the crate's pattern, less what others run, as `//...`
        # does on main: the programs are built and an unlisted target runs. A shard with no test of it would
        # build them alone, and `bazel test` fails a shard that ends up with no test at all.
        if p in only and p in map(crate, out) and not any(p in map(crate, s) for s in shards[: i - 1]):
            out = [x for x in out if crate(x) != p] + [p]
            minus += ["-" + u for j, s in enumerate(shards) if j != i - 1 for u in s if crate(u) == p]
    if i == 1:
        out += sorted(p for p in only if p not in known)
    return out + minus


def covers(pattern, unit):
    """Whether a Bazel pattern takes in `unit`, a target label or a crate's `//...` pattern."""
    if pattern in ("//...", unit):
        return True
    return pattern.endswith("/...") and unit.startswith((pattern[:-3], pattern[:-4] + ":"))


def misrun(outs, scope):
    """The units of `scope` that the shards' patterns `outs` do not run exactly once, with how often they run."""
    def runs(out, unit):
        return any(covers(p, unit) for p in out if not p.startswith("-")) and not any(
            covers(p[1:], unit) for p in out if p.startswith("-"))

    times = ((u, sum(runs(out, u) for out in outs)) for u in scope)
    return [(u, n) for u, n in times if n != 1]


def in_scope(weights, only=None, targets=None):
    """What a run of all shards has to run: each target of a split crate and each other crate, those in `only`."""
    out = []
    for d, _ in weights:
        crate = "//%s/..." % d
        if only is None or "//..." in only or crate in only:
            out += (targets or {}).get(d) or [crate]
    if only is not None and "//..." not in only:
        out += sorted(p for p in only if p not in {"//%s/..." % d for d, _ in weights})
    return out


def main_only(i, k, targets=None):
    """The targets of MAIN_ONLY that shard `i` of `k` runs: dealt in turn, from the last shard down."""
    return [t for n, t in enumerate(MAIN_ONLY if targets is None else targets) if k - n % k == i]


def bench_rows(j, b):
    import regress  # noqa: E402  (tools/bench)
    with open(regress.BASELINE) as fh:
        rows = regress.gate_config(json.load(fh), regress.load_gate_rows(regress.GATE_ROWS))[2]
    return deal_rows_by_cost(rows, j, b, load_cost()["bench"])


class MissingCost(ValueError):
    """A row to deal has no recorded cost in shard-cost.json: it would be dealt as a free row and could land
    beside a heavy one past the job's time limit."""


def deal_rows_by_cost(rows, j, b, seconds):
    """Rows of shard `j` of `b`, dealt by cost (`seconds`, every row must be listed), in `rows` order."""
    missing = [r for r in rows if r not in seconds]
    if missing:
        raise MissingCost("no recorded bench cost in tools/ci/shard-cost.json for: " + ", ".join(missing))
    order = {r: n for n, r in enumerate(rows)}
    mine = set(deal([(r, seconds[r]) for r in rows], b)[j - 1])
    return sorted(mine, key=order.get)


def all_rows(doc, extra=()):
    """Every `bench@seats` of a baseline's results in order, then the gated rows (`extra` too) it lacks,
    then every row the bench measures (run.py ROWS) that is still missing: a new report-only row has to be
    measured once to enter the baseline."""
    import regress  # noqa: E402  (tools/bench)
    import run  # noqa: E402  (tools/bench)
    rows = [f"{r['bench']}@{r['seats']}" for r in doc.get("results", []) if r.get("measured_at")]
    rows += [f"{r['bench']}@{r['seats']}" for r in doc.get("results", []) if not r.get("measured_at")]
    rows += [k for k in regress.gate_config(doc, extra)[2] if k not in rows]
    return rows + [k for k in (f"{n}@{s}" for n, s in run.ROWS) if k not in rows]


def skipped_rows(doc):
    """The baseline's rows the bench skips (`waiting`, no count: the @8 rows with no counter run): they measure
    nothing, so they cost no shard time and are not dealt (80 shards once held 16 of them alone, each paying a build)."""
    return [f"{r['bench']}@{r['seats']}" for r in doc.get("results", []) if r.get("waiting") and r.get("instructions") is None]


def bench_all_plan(doc, extra=()):
    """(measured rows, skipped rows) of the pins bot's run, both in `all_rows` order."""
    rows = all_rows(doc, extra)
    skip = set(skipped_rows(doc))
    return [r for r in rows if r not in skip], [r for r in rows if r in skip]


def bench_all_rows(j, b):
    """Shard `j` of `b`: the measurable rows dealt by cost; the skipped rows ride in shard 1 (run.py reports
    them as waiting at no cost, so the merge still sees every row)."""
    import regress  # noqa: E402  (tools/bench)
    with open(regress.BASELINE) as fh:
        rows, skipped = bench_all_plan(json.load(fh), regress.load_gate_rows(regress.GATE_ROWS))
    mine = deal_rows_by_cost(rows, j, b, load_cost()["bench"])
    return mine + (skipped if j == 1 else [])


def bench_default_shards():
    """How many shards the pins bot uses when GX_PINS_BENCH_SHARDS is unset: enough that the estimated wall of a
    shard (recorded seconds of the measurable rows, times BENCH_WALL_FACTOR, over the count) fits BENCH_PLAN_WALL,
    never fewer than BENCH_SHARDS_MIN."""
    import regress  # noqa: E402  (tools/bench)
    with open(regress.BASELINE) as fh:
        rows, _ = bench_all_plan(json.load(fh), regress.load_gate_rows(regress.GATE_ROWS))
    cost = load_cost()["bench"]
    total = sum(cost.get(r, 1) for r in rows)
    return max(BENCH_SHARDS_MIN, -(-int(total * BENCH_WALL_FACTOR) // BENCH_PLAN_WALL))


def deal_rows(rows, j, b):
    return [r for n, r in enumerate(rows) if n % b == j - 1]


# A shard builds nothing (tools/bench/buildonce.py builds once), so its job is its rows. The rows of a shard run
# in parallel (run.py runs 8 at once), so a shard takes far less than the sum of its rows' recorded seconds: shard
# 2 of 5 (17 rows, 1677 recorded seconds) measured 173 s wall, 13 min of CPU, on a box at load 80 (12-21), a factor
# of 0.103. The plan uses 0.15 and keeps a shard's estimated wall within BENCH_PLAN_WALL, 25 of the job's 30
# minutes (D-BENCH-DAILY-1221); with the cost file of today that allows one shard, so BENCH_SHARDS_MIN, the
# report pool's runners, sets the count: fewer shards leave a runner idle and make the run longer.
BENCH_WALL_FACTOR = 0.15
BENCH_PLAN_WALL = 1500
BENCH_SHARDS_MIN = 5
BENCH_SHARDS_MAX = 96


def bench_matrix(value=None):
    """JSON list of "J/B" shard specs for the pins bot; B is `value` (the GX_PINS_BENCH_SHARDS variable),
    bench_default_shards() when unset or not a number, kept within 1..96."""
    try:
        b = int(str(value or "").strip() or bench_default_shards())
    except ValueError:
        b = bench_default_shards()
    b = max(1, min(BENCH_SHARDS_MAX, b))
    return json.dumps([f"{j}/{b}" for j in range(1, b + 1)])


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="group", required=True)
    t = sub.add_parser("test")
    t.add_argument("shard", help="I/K")
    t.add_argument("--only", help="file of Bazel patterns, one per line (scope.py --bazel-tests)")
    t.add_argument("--main", action="store_true", help="add this shard's part of MAIN_ONLY")
    t.add_argument("--root", default=ROOT, help=argparse.SUPPRESS)
    bn = sub.add_parser("bench")
    bn.add_argument("shard", help="J/B")
    ba = sub.add_parser("bench-all")
    ba.add_argument("shard", help="J/B")
    rc = sub.add_parser("record")
    rc.add_argument("files", nargs="+")
    bm = sub.add_parser("bench-matrix")
    bm.add_argument("count", nargs="?", default="", help="shard count (default 48)")
    a = ap.parse_args(argv)
    if a.group == "bench-matrix":
        print(bench_matrix(a.count))
        return 0
    if a.group == "record":
        record(a.files)
        return 0
    try:
        i, k = parse_spec(a.shard)
    except ValueError as e:
        ap.error(str(e))
    try:
        return run_group(a, i, k)
    except MissingCost as e:
        print(f"shard.py: {e}", file=sys.stderr)
        return 1


def durations(path):
    """{test target: seconds} that one BEP file or job log shows."""
    found = {}
    with open(path, errors="replace") as fh:
        for line in fh:
            if line.startswith("{"):
                event = json.loads(line)
                result = event.get("testResult")
                if result and result.get("status") == "PASSED":
                    label = event["id"]["testResult"]["label"]
                    found[label] = max(found.get(label, 0), int(result.get("testAttemptDurationMillis", 0)) / 1000)
                continue
            m = re.search(r"Testing (//[^;\s]+); (\d+)s (?!disk-cache|remote-cache)", line)
            if m:
                found[m.group(1)] = max(found.get(m.group(1), 0), int(m.group(2)))
    return found


def record(files, path=COST):
    """Folds the durations of `files` into the cost file's "targets" and the named crates' "test" entries."""
    new = {}
    for f in files:
        for label, sec in durations(f).items():
            new[label] = max(new.get(label, 0), sec)
    with open(path) as fh:
        doc = json.load(fh)
    targets = {**doc.get("targets", {}), **{x: round(s) for x, s in new.items() if x not in MAIN_ONLY}}
    doc["targets"] = dict(sorted(targets.items()))
    for crate in {x.split(":")[0] for x in new if x.startswith("//crates/")}:
        doc["test"][crate[len("//crates/"):]] = sum(s for x, s in targets.items() if x.split(":")[0] == crate)
    with open(path, "w") as fh:
        json.dump(doc, fh, indent=1)
        fh.write("\n")


def run_group(a, i, k):
    if a.group == "test":
        only = None
        if a.only:
            with open(a.only) as fh:
                only = {ln.strip() for ln in fh if ln.strip()}
        cost = load_cost()
        weights = crate_weights(a.root, cost["test"])
        split = heavy_crates(weights, k)
        if only is not None and "//..." not in only:
            split = [d for d in split if "//%s/..." % d in only]
        try:
            targets = query_targets(a.root, split) if split else {}
        except (OSError, subprocess.CalledProcessError) as e:
            print(f"shard.py: cannot list the test targets of {', '.join(split)}: {e}", file=sys.stderr)
            return 1
        # All K shards, not only this one: a target that no shard runs would pass unseen.
        outs = [test_patterns(weights, j, k, only, targets, cost["targets"]) for j in range(1, k + 1)]
        wrong = misrun(outs, in_scope(weights, only, targets))
        if wrong:
            print("shard.py: not run by exactly one shard: " + ", ".join(f"{u} ({n})" for u, n in wrong), file=sys.stderr)
            return 1
        for ln in outs[i - 1]:
            print(ln)
        for ln in main_only(i, k) if a.main else []:
            print(ln)
    elif a.group == "bench-all":
        print(",".join(bench_all_rows(i, k)))
    else:
        print(",".join(bench_rows(i, k)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
