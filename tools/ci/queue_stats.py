#!/usr/bin/env python3
"""Measures the merge queue from the forge's API: one row per batch, then the go or no-go measures.

    python3 tools/ci/queue_stats.py [--repo OWNER/NAME] [--engine native|batch|auto] [--base main]
        --since 6h|ISO [--until ISO] [--json OUT] [--tsv OUT] [--go] [--max-calls N]
    python3 tools/ci/queue_stats.py --live

Two engines, one set of numbers (docs/hld/23-merge-queue.md, "Measures and the go or no-go"):
  native  one merge group per entry: branch gh-readonly-queue/BASE/pr-N-SHA, workflow gate,
          event merge_group. One row per merge-group run.
  batch   a draft pull request on mergify/merge-queue/ID whose description lists its members;
          the workflow gate runs on it. One row per batch.
  auto    batch when any batch branch exists in the window, else native.

All arithmetic is in pure functions over parsed API dicts (tested from tools/ci/fixtures/queue/);
the fetch_* layer shells out to `gh`, read-only, and counts its calls against --max-calls.
Standard library only.
"""

import argparse
import datetime
import json
import re
import subprocess
import sys
from pathlib import Path

GATE = "gate"
BATCH_PREFIX = "mergify/merge-queue/"
LONGEST_JOB_LIMIT_S = 600
PER_BATCH_MIN_MEAN = 4
PER_BATCH_MIN_WAITING = 4
RUNS_PER_MERGE_MAX = 0.5
QUEUE_TO_MERGE_MEDIAN_S = 15 * 60
MERGE_LAG_S = 900  # a batch's members merge up to this long after its last job ends
SKEW_S = 60
WAIT_JOB_S = 120
HOSTED_RE = re.compile(r"GitHub Actions \d+$")


# ---- time and small statistics -------------------------------------------------------------

def parse_ts(s):
    """ISO 8601 with a trailing Z or offset, to epoch seconds; None for a missing value."""
    if not s:
        return None
    return datetime.datetime.fromisoformat(s.replace("Z", "+00:00")).timestamp()


def iso(t):
    if t is None:
        return None
    return datetime.datetime.fromtimestamp(t, datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def parse_since(text, now):
    """`6h`, `90m`, `2d` relative to now, or an ISO timestamp."""
    m = re.fullmatch(r"(\d+)([mhd])", text)
    if m:
        return now - int(m.group(1)) * {"m": 60, "h": 3600, "d": 86400}[m.group(2)]
    return parse_ts(text)


def median(xs):
    xs = sorted(xs)
    n = len(xs)
    if not n:
        return None
    return xs[n // 2] if n % 2 else (xs[n // 2 - 1] + xs[n // 2]) / 2


def percentile(xs, p):
    """Nearest rank."""
    xs = sorted(xs)
    if not xs:
        return None
    k = max(1, -(-len(xs) * p // 100))
    return xs[int(k) - 1]


# ---- parsing --------------------------------------------------------------------------------

MEMBER_RE = re.compile(r"/pull/(\d+)|(?<![\w/])#(\d+)\b")


def parse_members(body):
    """Pull request numbers in a batch description: `#123` and pull request URLs, in order of
    first appearance. The real format is pinned later from a lab batch; only this changes."""
    out = []
    for m in MEMBER_RE.finditer(body or ""):
        n = int(m.group(1) or m.group(2))
        if n not in out:
            out.append(n)
    return out


def native_member(branch):
    m = re.fullmatch(r"gh-readonly-queue/[^/]+/pr-(\d+)-[0-9a-f]+", branch or "")
    return int(m.group(1)) if m else None


def job_seconds(job):
    a, b = parse_ts(job.get("started_at")), parse_ts(job.get("completed_at"))
    return max(0.0, b - a) if a is not None and b is not None else 0.0


def job_row(job):
    return {
        "name": job.get("name"),
        "seconds": job_seconds(job),
        "conclusion": job.get("conclusion"),
        "runner": job.get("runner_name"),
        "attempt": job.get("run_attempt") or 1,
        "started": job.get("started_at"),
        "completed": job.get("completed_at"),
    }


def run_outcome(runs):
    """green, red, cancelled or running, from the latest of a row's gate runs."""
    if not runs:
        return "running"
    last = max(runs, key=lambda r: (r.get("created_at") or "", r.get("id") or 0))
    if last.get("status") != "completed":
        return "running"
    c = last.get("conclusion")
    if c == "success":
        return "green"
    if c in ("failure", "timed_out", "action_required", "startup_failure"):
        return "red"
    return "cancelled"


# ---- rows -----------------------------------------------------------------------------------

def merge_time(info, n):
    return parse_ts((info.get(n) or {}).get("mergedAt"))


def build_row(rid, created, runs, jobs_by_run, members, outcome, pr_info, head_sha, closed=None):
    jobs = [job_row(j) for r in runs for j in jobs_by_run.get(r["id"], [])]
    starts = [parse_ts(j["started"]) for j in jobs if j["started"]]
    ends = [parse_ts(j["completed"]) for j in jobs if j["completed"]]
    wall = (max(ends) - min(starts)) if starts and ends else 0.0
    finished = max(ends) if ends else None
    if closed is not None and outcome != "running":
        finished = max(closed, finished or 0)
    failing = next((j["name"] for j in jobs if j["conclusion"] in ("failure", "timed_out")), None)
    return {
        "id": rid,
        "created": created,
        "finished": iso(finished),
        "members": members,
        "outcome": outcome,
        "merged": 0,
        "merged_prs": [],
        "left": [],
        "failing_job": failing,
        "runs": len(runs),
        "jobs": [{k: j[k] for k in ("name", "seconds", "conclusion", "runner", "attempt")} for j in jobs],
        "longest_job_s": max((j["seconds"] for j in jobs), default=0.0),
        "wall_s": wall,
        "runner_s": sum(j["seconds"] for j in jobs),
        "tree_equal": "n/a",
        "head_sha": head_sha,
        "merge_oid": None,
    }


def native_rows(runs, jobs_by_run, pr_info, base="main"):
    rows = []
    prefix = f"gh-readonly-queue/{base}/"
    for r in sorted(runs, key=lambda r: r["created_at"]):
        if r.get("name") != GATE or r.get("event") != "merge_group":
            continue
        if not (r.get("head_branch") or "").startswith(prefix):
            continue
        n = native_member(r["head_branch"])
        if n is None:
            continue
        rows.append(build_row(str(r["id"]), r["created_at"], [r], jobs_by_run, [n],
                              run_outcome([r]), pr_info, r.get("head_sha")))
    finish_rows(rows, pr_info)
    return rows


def batch_rows(runs, jobs_by_run, prs, pr_info):
    by_branch = {}
    for r in runs:
        if r.get("name") == GATE and (r.get("head_branch") or "").startswith(BATCH_PREFIX):
            by_branch.setdefault(r["head_branch"], []).append(r)
    rows = []
    for pr in sorted(prs, key=lambda p: p["createdAt"]):
        branch = pr.get("headRefName") or ""
        if not branch.startswith(BATCH_PREFIX):
            continue
        rs = by_branch.get(branch, [])
        outcome = run_outcome(rs)
        if outcome == "running" and pr.get("state") != "OPEN" and rs:
            outcome = "cancelled"
        row = build_row(branch[len(BATCH_PREFIX):], pr["createdAt"], rs, jobs_by_run,
                        parse_members(pr.get("body")), outcome, pr_info, pr.get("headRefOid"),
                        parse_ts(pr.get("closedAt")))
        rows.append(row)
    finish_rows(rows, pr_info)
    return rows


def finish_rows(rows, pr_info):
    """Fill `merged`, `left` and `merge_oid`. A pull request merged by the green row that carries
    it and ended last before the merge (a rebuilt group that also went green merged nothing). A
    member left a row when it is not merged and no later row that is a subset of this one (a
    split half) carries it on."""
    for n in {m for r in rows for m in r["members"]}:
        t = merge_time(pr_info, n)
        if t is None:
            continue
        cand = [r for r in rows if n in r["members"] and r["outcome"] == "green" and r["finished"]
                and parse_ts(r["created"]) <= t and 0 <= t - parse_ts(r["finished"]) + SKEW_S <= MERGE_LAG_S]
        if cand:
            max(cand, key=lambda r: parse_ts(r["finished"]))["merged_prs"].append(n)
    for r in rows:
        r["merged"] = len(r["merged_prs"])
    for i, row in enumerate(rows):
        children = [c for c in rows[i + 1:] if set(c["members"]) < set(row["members"])]
        carried = {m for c in children for m in c["members"]}
        merged_anywhere = {n for n in row["members"] if merge_time(pr_info, n) is not None}
        if row["outcome"] in ("red", "cancelled"):
            for m in row["members"]:
                if m not in carried and m not in merged_anywhere:
                    row["left"].append({"pr": m, "job": row["failing_job"]})
        if row["merged_prs"]:
            last = max(row["merged_prs"], key=lambda n: merge_time(pr_info, n))
            row["merge_oid"] = (pr_info.get(last) or {}).get("mergeCommit")


def trees_needed(rows):
    return sorted({s for r in rows if r["outcome"] == "green" and r["merge_oid"]
                   for s in (r["head_sha"], r["merge_oid"]) if s})


def fill_tree_equal(rows, trees):
    for r in rows:
        if r["outcome"] != "green" or not r["merge_oid"]:
            r["tree_equal"] = "n/a"
            continue
        a, b = trees.get(r["head_sha"]), trees.get(r["merge_oid"])
        r["tree_equal"] = "n/a" if a is None or b is None else ("yes" if a == b else "no")


# ---- measures -------------------------------------------------------------------------------

def entry_time(info, n, merged_at, engine):
    """When a pull request entered the queue before it merged, from its timeline events."""
    want = "ADDED_TO_MERGE_QUEUE_EVENT" if engine == "native" else "LABELED_EVENT"
    best = None
    for e in (info.get(n) or {}).get("events", []):
        t = parse_ts(e.get("at"))
        if e.get("type") != want or t is None or t > merged_at:
            continue
        if want == "LABELED_EVENT" and e.get("label") != "queue":
            continue
        best = t if best is None or t > best else best
    return best


def queue_to_merge(pr_info, engine):
    out = []
    for n, p in pr_info.items():
        m = parse_ts(p.get("mergedAt"))
        s = entry_time(pr_info, n, m, engine) if m is not None else None
        if s is not None:
            out.append(m - s)
    return out


def waiting_counts(rows, pr_info, engine):
    """For each row (None when no member's queue events are known), how many pull requests waited at its creation: every member of any row that
    had entered the queue (its entry event, or else its first row) and had not yet merged."""
    first = {}
    for r in rows:
        for m in r["members"]:
            first.setdefault(m, parse_ts(r["created"]))
    out = []
    for r in rows:
        t = parse_ts(r["created"])
        if not any((pr_info.get(m) or {}).get("events") for m in r["members"]):
            out.append(None)
            continue
        n = 0
        for m, f in first.items():
            mt = merge_time(pr_info, m)
            e = entry_time(pr_info, m, mt if mt is not None else t, engine) if pr_info.get(m) else None
            e = e if e is not None else f
            if e <= t and (mt is None or mt >= t):
                n += 1
        out.append(n)
    return out


def split_after_rerun(rows):
    """Rows with a re-run job whose members were then cut into a later, smaller row."""
    bad = []
    for i, r in enumerate(rows):
        if any(j["attempt"] > 1 for j in r["jobs"]) and any(
                set(c["members"]) < set(r["members"]) for c in rows[i + 1:]):
            bad.append(r["id"])
    return bad


def runner_use(jobs_all, since, until):
    """Busy seconds per runner over the window, clipped to it, as a share of the window."""
    window = until - since
    busy = {}
    for j in jobs_all:
        a, b = parse_ts(j.get("started_at")), parse_ts(j.get("completed_at"))
        name = j.get("runner_name")
        if a is None or b is None or not name:
            continue
        busy[name] = busy.get(name, 0.0) + max(0.0, min(b, until) - max(a, since))
    return {k: {"busy_s": v, "share": v / window if window > 0 else 0.0} for k, v in sorted(busy.items())}


def measures(rows, pr_info, jobs_all, since, until, engine):
    out = []

    def add(name, value, rule, ok=None, detail=""):
        out.append({"measure": name, "value": value, "rule": rule, "verdict":
                    None if ok is None else ("PASS" if ok else "FAIL"), "detail": detail})

    breaches = [(r["id"], j["name"], j["seconds"]) for r in rows for j in r["jobs"]
                if j["seconds"] >= LONGEST_JOB_LIMIT_S]
    longest = max((r["longest_job_s"] for r in rows), default=0.0)
    add("longest job", f"{longest:.0f} s", f"under {LONGEST_JOB_LIMIT_S} s", not breaches,
        "; ".join(f"run {a} job {b} {c:.0f} s" for a, b, c in breaches[:5])
        + (f"; and {len(breaches) - 5} more" if len(breaches) > 5 else ""))

    sizes = [len(r["members"]) for r in rows]
    waits = waiting_counts(rows, pr_info, engine)
    plain = sum(sizes) / len(sizes) if sizes else 0.0
    dist = {}
    for s in sizes:
        dist[s] = dist.get(s, 0) + 1
    busy = [s for s, w in zip(sizes, waits) if w is not None and w >= PER_BATCH_MIN_WAITING]
    if busy:
        mean = sum(busy) / len(busy)
        add("pull requests per batch", f"mean {mean:.2f} over {len(busy)} batches with {PER_BATCH_MIN_WAITING}+ waiting",
            f"mean of {PER_BATCH_MIN_MEAN} or more", mean >= PER_BATCH_MIN_MEAN, f"all-batch mean {plain:.2f}; sizes {dict(sorted(dist.items()))}")
    else:
        add("pull requests per batch", f"mean {plain:.2f} (n/a: no batch formed with {PER_BATCH_MIN_WAITING}+ waiting)",
            f"mean of {PER_BATCH_MIN_MEAN} or more", None, f"sizes {dict(sorted(dist.items()))}")

    merged = len({n for r in rows for n in r["merged_prs"]})
    runs_n = sum(r["runs"] for r in rows)
    per = runs_n / merged if merged else None
    add("gate runs per merged pull request", f"{runs_n} / {merged} = {per:.2f}" if per is not None else f"{runs_n} / 0",
        f"{RUNS_PER_MERGE_MAX} or fewer", per is not None and per <= RUNS_PER_MERGE_MAX)

    rs = sum(r["runner_s"] for r in rows)
    add("runner minutes per merged pull request", f"{rs / 60 / merged:.1f}" if merged else "n/a", "reported")

    g, rd = sum(r["outcome"] == "green" for r in rows), sum(r["outcome"] == "red" for r in rows)
    add("red batch rate", f"{rd} / {g + rd} = {rd / (g + rd):.2f}" if g + rd else "n/a", "reported")

    tmo = [(r["id"], j["name"]) for r in rows for j in r["jobs"] if j["conclusion"] == "timed_out" or j["attempt"] > 1]
    bad = split_after_rerun(rows)
    add("timeouts", f"{len(tmo)} jobs timed out or re-run", "a re-run then a split of the batch is FAIL",
        not bad if tmo else None if not bad else False,
        "; ".join(f"{a}: {b}" for a, b in tmo) + (f"; split after re-run: {bad}" if bad else ""))

    green = [r for r in rows if r["outcome"] == "green"]
    eq = [r for r in green if r["tree_equal"] != "n/a"]
    no = [r["id"] for r in eq if r["tree_equal"] == "no"]
    add("tree equality", f"{len(eq) - len(no)} yes, {len(no)} no, {len(green) - len(eq)} n/a of {len(green)} green",
        "every one yes", (not no) if eq else None, f"differs: {no}" if no else "")

    q = queue_to_merge(pr_info, engine)
    if q:
        md, p90 = median(q), percentile(q, 90)
        add("queue to merge", f"median {md / 60:.1f} min, p90 {p90 / 60:.1f} min over {len(q)}",
            f"median {QUEUE_TO_MERGE_MEDIAN_S // 60} min or less", md <= QUEUE_TO_MERGE_MEDIAN_S)
    else:
        add("queue to merge", "n/a (no entry events)", f"median {QUEUE_TO_MERGE_MEDIAN_S // 60} min or less")

    use = runner_use(jobs_all, since, until)
    hosted = [v for k, v in use.items() if HOSTED_RE.match(k)]
    own = [f"{k} {v['share']:.1%}" for k, v in use.items() if not HOSTED_RE.match(k)]
    if hosted:
        own.append(f"hosted ({len(hosted)} runners) {sum(v['busy_s'] for v in hosted) / 3600:.1f} busy h")
    add("runner use", ", ".join(own) or "n/a", "reported")
    return out, use


# ---- output ---------------------------------------------------------------------------------

TSV_COLS = ["id", "created", "finished", "members", "outcome", "merged", "left", "longest_job_s",
            "wall_s", "runner_s", "tree_equal"]


def tsv_line(row):
    cells = []
    for c in TSV_COLS:
        v = row[c]
        if c == "members":
            v = ",".join(map(str, v))
        elif c == "left":
            v = ",".join(f"{x['pr']}:{x['job'] or '?'}" for x in v)
        elif isinstance(v, float):
            v = f"{v:.0f}"
        cells.append("" if v is None else str(v))
    return "\t".join(cells)


def render(rows, ms, go):
    lines = ["\t".join(TSV_COLS)] + [tsv_line(r) for r in rows] + [""]
    for m in ms:
        tag = f"[{m['verdict']}] " if go and m["verdict"] else ""
        lines.append(f"{tag}{m['measure']}: {m['value']}  (go: {m['rule']})" + (f"  {m['detail']}" if m["detail"] else ""))
    return "\n".join(lines)


# ---- fetch layer (gh, read-only; not unit-tested) ---------------------------------------------

class Gh:
    def __init__(self, repo, max_calls, cache=None):
        self.repo, self.max_calls, self.calls, self.cache = repo, max_calls, 0, cache

    def cached(self, key, fn):
        """Immutable replies (a finished run's jobs, a commit's tree) are kept under --cache."""
        f = Path(self.cache) / (key + ".json") if self.cache else None
        if f is not None and f.exists():
            return json.loads(f.read_text())
        v = fn()
        if f is not None:
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_text(json.dumps(v))
        return v

    def _run(self, args):
        if self.calls >= self.max_calls:
            raise RuntimeError(f"api call budget {self.max_calls} spent")
        self.calls += 1
        p = subprocess.run(["gh"] + args, capture_output=True, text=True)
        if p.returncode:
            raise RuntimeError(f"gh {' '.join(args[:3])} failed: {p.stderr.strip()[:200]}")
        return p.stdout

    def ndjson(self, path, jq, fields=()):
        args = ["api", "-X", "GET", path.format(repo=self.repo), "--paginate", "-q", jq]
        for k, v in fields:
            args += ["-f", f"{k}={v}"]
        return [json.loads(x) for x in self._run(args).splitlines() if x.strip()]

    def graphql(self, query, **vars_):
        args = ["api", "graphql", "-f", f"query={query}"]
        for k, v in vars_.items():
            args += ["-f", f"{k}={v}"]
        return json.loads(self._run(args))


RUN_JQ = ".workflow_runs[]|{id,name,event,status,conclusion,head_branch,head_sha,created_at,run_started_at,updated_at,run_attempt}"
JOB_JQ = ".jobs[]|{id,name,status,conclusion,started_at,completed_at,runner_name,run_attempt,created_at}"


def fetch_runs(gh, since, until):
    rng = f"{iso(since)}..{iso(until)}"
    return gh.ndjson("repos/{repo}/actions/runs", RUN_JQ, [("created", rng), ("per_page", 100)])


def fetch_jobs(gh, run_id):
    return gh.cached(f"jobs-{run_id}", lambda: gh.ndjson(
        f"repos/{{repo}}/actions/runs/{run_id}/jobs", JOB_JQ, [("per_page", 100)]))


PR_QUERY = """query($q:String!,$after:String){search(query:$q,type:ISSUE,first:50,after:$after){
pageInfo{hasNextPage endCursor} nodes{... on PullRequest{number mergedAt mergeCommit{oid}
timelineItems(first:100,itemTypes:[LABELED_EVENT,ADDED_TO_MERGE_QUEUE_EVENT]){nodes{__typename
... on LabeledEvent{createdAt label{name}} ... on AddedToMergeQueueEvent{createdAt}}}}}}}"""


def fetch_pr_info(gh, since, until):
    """Pull requests merged in the window, with their queue entry events."""
    q = f"repo:{gh.repo} is:pr is:merged merged:{iso(since)}..{iso(until)}"
    info, after = {}, ""
    while True:
        d = gh.graphql(PR_QUERY, q=q, after=after)["data"]["search"]
        for n in d["nodes"]:
            ev = [{"type": e["__typename"].replace("AddedToMergeQueueEvent", "ADDED_TO_MERGE_QUEUE_EVENT")
                   .replace("LabeledEvent", "LABELED_EVENT"), "at": e["createdAt"],
                   "label": (e.get("label") or {}).get("name")} for e in n["timelineItems"]["nodes"]]
            info[n["number"]] = {"mergedAt": n["mergedAt"], "mergeCommit": (n["mergeCommit"] or {}).get("oid"),
                                 "events": ev}
        if not d["pageInfo"]["hasNextPage"]:
            return info
        after = d["pageInfo"]["endCursor"]


def fetch_batch_prs(gh, since):
    out = gh._run(["pr", "list", "-R", gh.repo, "--state", "all", "-L", "300", "--search",
                   f"head:{BATCH_PREFIX} created:>={iso(since)}", "--json",
                   "number,headRefName,headRefOid,baseRefName,body,createdAt,closedAt,mergedAt,state"])
    return json.loads(out)


def fetch_trees(gh, shas):
    return {s: gh.cached(f"tree-{s}", lambda s=s: gh._run(
        ["api", f"repos/{gh.repo}/git/commits/{s}", "-q", ".tree.sha"]).strip()) for s in shas}


def pick_engine(engine, runs):
    if engine != "auto":
        return engine
    return "batch" if any((r.get("head_branch") or "").startswith(BATCH_PREFIX) for r in runs) else "native"


def run_stats(gh, args, now):
    since = parse_since(args.since, now)
    until = parse_since(args.until, now) if args.until else now
    runs = fetch_runs(gh, since, until)
    engine = pick_engine(args.engine, runs)
    queue_runs = [r for r in runs if r.get("name") == GATE and (
        (r.get("event") == "merge_group") if engine == "native" else (r.get("head_branch") or "").startswith(BATCH_PREFIX))]
    others = [r for r in runs if r not in queue_runs and r.get("conclusion") != "skipped"]
    jobs_by_run, missing = {}, 0
    for r in queue_runs + others:
        if r["status"] != "completed" and r not in queue_runs:
            continue
        try:
            jobs_by_run[r["id"]] = fetch_jobs(gh, r["id"])
        except RuntimeError as e:
            if "budget" not in str(e):
                raise
            missing += 1
    pr_info = fetch_pr_info(gh, since, until)
    if engine == "batch":
        rows = batch_rows(runs, jobs_by_run, fetch_batch_prs(gh, since), pr_info)
    else:
        rows = native_rows(runs, jobs_by_run, pr_info, args.base)
    try:
        fill_tree_equal(rows, fetch_trees(gh, trees_needed(rows)))
    except RuntimeError as e:
        print(f"tree check skipped: {e}", file=sys.stderr)
    jobs_all = [j for js in jobs_by_run.values() for j in js]
    ms, use = measures(rows, pr_info, jobs_all, since, until, engine)
    meta = {"repo": gh.repo, "engine": engine, "since": iso(since), "until": iso(until),
            "api_calls": gh.calls, "runs_without_jobs": missing}
    return rows, ms, use, meta


# ---- --live -----------------------------------------------------------------------------------

LIVE_QUERY = """query($o:String!,$n:String!,$b:String!){repository(owner:$o,name:$n){
mergeQueue(branch:$b){entries(first:50){nodes{position state enqueuedAt pullRequest{number title}}}}}}"""


def waiting_jobs(jobs, now):
    return [j for j in jobs if j.get("status") == "queued" and now - parse_ts(j["created_at"]) > WAIT_JOB_S]


def live(gh, base, now):
    owner, name = gh.repo.split("/")
    q = gh.graphql(LIVE_QUERY, o=owner, n=name, b=base)["data"]["repository"]["mergeQueue"]
    for e in ((q or {}).get("entries") or {}).get("nodes", []):
        print(f"native entry {e['position']}: #{e['pullRequest']['number']} {e['state']} since {e['enqueuedAt']}")
    prs = [p for p in fetch_batch_prs(gh, now - 86400) if p["state"] == "OPEN"]
    runs = [r for st in ("in_progress", "queued") for r in gh.ndjson(
        "repos/{repo}/actions/runs", RUN_JQ, [("status", st), ("per_page", 100)])]
    for p in prs:
        print(f"batch {p['headRefName'][len(BATCH_PREFIX):]} base {p['baseRefName']} members {parse_members(p['body'])}")
    gate_runs = [r for r in runs if r["name"] == GATE and r["status"] != "completed"]
    for r in gate_runs:
        print(f"run {r['id']} {r['head_branch']} {r['status']}")
        jobs = fetch_jobs(gh, r["id"])
        for j in jobs:
            a = parse_ts(j.get("started_at"))
            el = (now - a) if a is not None and not j.get("completed_at") else job_seconds(j)
            print(f"  {j['name']}: {j['status']} {j.get('conclusion') or ''} {el:.0f} s {j.get('runner_name') or ''}")
        for j in waiting_jobs(jobs, now):
            print(f"  WAITING for a runner {now - parse_ts(j['created_at']):.0f} s: {j['name']}")
    if not gate_runs and not prs:
        print("no batch or merge-group run in flight")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--repo", default="mtg-by-numbers/gaussian")
    ap.add_argument("--engine", choices=["native", "batch", "auto"], default="auto")
    ap.add_argument("--base", default="main")
    ap.add_argument("--since")
    ap.add_argument("--until")
    ap.add_argument("--json")
    ap.add_argument("--tsv")
    ap.add_argument("--go", action="store_true")
    ap.add_argument("--live", action="store_true")
    ap.add_argument("--max-calls", type=int, default=140)
    ap.add_argument("--cache", help="directory for immutable replies (finished runs' jobs, trees)")
    args = ap.parse_args(argv)
    now = datetime.datetime.now(datetime.timezone.utc).timestamp()
    gh = Gh(args.repo, args.max_calls, args.cache)
    if args.live:
        live(gh, args.base, now)
        return 0
    if not args.since:
        ap.error("--since is required")
    rows, ms, use, meta = run_stats(gh, args, now)
    print(render(rows, ms, args.go))
    print(f"[{meta['api_calls']} api calls; {meta['runs_without_jobs']} runs without jobs]")
    if args.json:
        Path(args.json).parent.mkdir(parents=True, exist_ok=True)
        Path(args.json).write_text(json.dumps({"meta": meta, "rows": rows, "measures": ms, "runner_use": use}, indent=1))
    if args.tsv:
        Path(args.tsv).write_text("\n".join(["\t".join(TSV_COLS)] + [tsv_line(r) for r in rows]) + "\n")
    return 1 if args.go and any(m["verdict"] == "FAIL" for m in ms) else 0


if __name__ == "__main__":
    sys.exit(main())
