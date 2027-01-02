#!/usr/bin/env python3
"""Chained drift (#4348): the exact cost of every merge to main, multiplied since a fixed reference, and the daily
retro that names what spent it.

The per-pull-request check (widecheck.py) compares a pull request's base and head; a limit per pull request cannot
stop creep (93 merges a day at +0.5% each halves speed in under 140 merges). This keeps the ratio of every merge,
HEAD^1 to HEAD on main, over the games whose play is the same on both sides: like for like, so a merge that
re-deals games does not move it. Multiplied in order they give the drift since any commit.

  python3 -I tools/bench/drift.py plan --data FILE [--pending FILE] --to SHA --out DIR [--per-shard N] [--max-shards K]
  python3 -I tools/bench/drift.py chain --from SHA --to SHA --src DIR --records FILE [--cache DIR] [--deadline S]
  python3 -I tools/bench/drift.py prs --repo OWNER/NAME --out FILE [--data FILE] [--to SHA]
  python3 -I tools/bench/drift.py ledger --data FILE --to SHA [--records FILE...] [--prs FILE] [--plan FILE]
      [--retro DIR] [--page FILE] [--date YYYY-MM-DD]

All of it runs once a day, in the pins workflow opsd dispatches at 07:00 UTC (gaussian-ops D-BENCH-DAILY-1221).
`plan` lists the first-parent merges since the ledger's last that change what `play` is built from and deals
them, in order, into contiguous runs of at most `--per-shard` merges for at most `--max-shards` shards; what
does not fit is carried: the ledger stops before it, the retro lists it, and the next day's run measures it first.
Each shard runs `chain` over its run: every commit built incrementally in one source directory (`--src`, kept on
the runner between days) and played once, as the head of one merge and the base of the next; a build already in
the box cache (the fast, wide check's, keyed by build inputs) is taken from it, and each new build is put there.
A merge whose build inputs are those of its parent costs exactly nothing and is not built. `ledger` appends the
merges up to the plan's end to docs/bench/deck-cost-merges.json from the shards' records (a merge with none is
listed as not measured, never as free), writes the retro (retro.md and retro.json: the drift since the last retro
and since the reference, every merge since the last retro by cost, accepted rule costs apart, the top 10 with their
replay commands, why the pull request check let each merge over +0.5% through, and the merges carried) and the
running total on docs/bench/deck-cost-drift.md.

The reference commit is the owner's: docs/hld/spec/widecheck-reference.json (protected, owner-ok), the commit the
bench's drift reference names. An accepted rule cost is a pull request with the label `accepted-cost` and a body
line `Accepted cost: <rule id>` (a CR id such as 702.19c); it still counts in the drift and is listed apart.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import widecheck as W  # noqa: E402

ROOT = W.ROOT
REFERENCE = os.path.join(ROOT, "docs", "hld", "spec", "widecheck-reference.json")
LEDGER = os.path.join(ROOT, "docs", "bench", "deck-cost-merges.json")
CACHE = os.path.join(os.path.expanduser("~"), ".cache", "gaussian", "widecheck")
RETRO_OVER = 0.005  # a merge over +0.5% gets a "why did the gate let it through" line
ACCEPTED_LABEL = "accepted-cost"
ACCEPTED_LINE = re.compile(r"^\s*Accepted cost:\s*(\S.*?)\s*$", re.M | re.I)
PER_SHARD = 20  # merges a 30-minute shard measures: a warm one took 48 s (median; 71 s p90), plus the first build
MAX_SHARDS = 8  # the default ceiling (the workflow passes GX_DRIFT_SHARDS)
KEEP_DAYS = 30  # merges older than this fold into the ledger's `before` product (about 600 bytes a merge, 90 a day: ~1.6 MB)


def first_parents(frm, to, root=ROOT):
    """The first-parent commits after `frm` up to `to`, oldest first."""
    out = W.git("rev-list", "--first-parent", "--reverse", f"{frm}..{to}", cwd=root)
    return out.split() if out else []


def pr_number(sha, root=ROOT):
    m = re.search(r"\(#(\d+)\)\s*$", W.git("log", "-1", "--format=%s", sha, cwd=root))
    return int(m.group(1)) if m else None


def commit_date(sha, root=ROOT):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(int(W.git("log", "-1", "--format=%ct", sha, cwd=root) or 0)))


def record(base_sha, head_sha, base, head, root=ROOT):
    """One merge's record from its two runs (widecheck.run data)."""
    t = W.tally(base, head)
    same = sorted((m for m in t["moved"] if m[2]), key=lambda m: -m[0])
    ratio = t["ratio"]
    worst_deck = max(t["decks"].values(), default=1.0)
    return {"sha": head_sha, "parent": base_sha, "pr": pr_number(head_sha, root), "date": commit_date(head_sha, root),
            "status": "measured" if ratio is not None else "unmeasured",
            "why": "" if ratio is not None else "no game kept its play",
            "ratio": None if ratio is None else round(ratio, 7), "n_same": t["n_same"], "n_changed": t["n_changed"],
            "changed_ratio": None if t["changed_ratio"] is None else round(t["changed_ratio"], 5),
            "decks": {d: round(r, 5) for d, r in sorted(t["decks"].items())},
            "worst": [[k, round(r, 5)] for r, k, _ in same[:3]],
            "gaps": len(t["gaps"]), "gap": t["gaps"][0][:160] if t["gaps"] else "",
            "gate_flagged": bool(ratio is not None and (ratio > 1 + W.TOTAL or worst_deck > 1 + W.DECK))}


def free_record(base_sha, head_sha, root=ROOT):
    """A merge that changes nothing play is built from: the same binary, exactly no cost."""
    return {"sha": head_sha, "parent": base_sha, "pr": pr_number(head_sha, root), "date": commit_date(head_sha, root),
            "status": "same-build", "why": "", "ratio": 1.0, "n_same": None, "n_changed": 0, "changed_ratio": None,
            "decks": {}, "worst": [], "gaps": 0, "gap": "", "gate_flagged": False}


def sync(src, sha, root=ROOT):
    """Brings the source directory `src` to `sha`'s tree, writing only the files that differ (so cargo rebuilds only
    what changed), with a private index; the objects come from `root`."""
    os.makedirs(src, exist_ok=True)
    env = dict(os.environ, GIT_INDEX_FILE=os.path.join(src, ".gx-index"), GIT_WORK_TREE=src)
    tree_file = os.path.join(src, ".gx-tree")
    old = ""
    if os.path.exists(tree_file):
        with open(tree_file) as f:
            old = f.read().strip()

    def git(*args):
        return subprocess.run(["git", "-C", root, *args], env=env, capture_output=True, text=True)

    # A run killed in the middle leaves the index locked; a directory moved to another disk has new file stamps.
    lock = env["GIT_INDEX_FILE"] + ".lock"
    if os.path.exists(lock):
        os.remove(lock)
    new = f"{sha}^{{tree}}"
    done = None
    if old and W.git("cat-file", "-t", old, cwd=root) == "tree":
        git("update-index", "-q", "--refresh")
        done = git("read-tree", "-m", "-u", old, new)
    if done is None or done.returncode:
        done = git("read-tree", "--reset", "-u", new)
    if done.returncode:
        sys.exit(f"drift: {src} does not take the tree of {sha}: {done.stderr.strip()[:400]}")
    with open(tree_file, "w") as f:
        f.write(W.git("rev-parse", f"{sha}^{{tree}}", cwd=root))


def cached(cache, key):
    """The box cache's fast play for build key `key` (widecheck.build's layout), or None."""
    path = os.path.join(cache, "bin", f"{key}-fast", "play")
    return path if os.path.isfile(path) else None


def publish(cache, key, path):
    """Copies a play just built into the box cache, by a rename, so a reader sees the whole file or none."""
    dest = os.path.join(cache, "bin", f"{key}-fast", "play")
    if os.path.isfile(dest):
        return dest
    os.makedirs(os.path.dirname(dest), exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=".play-", dir=os.path.dirname(dest))
    with os.fdopen(fd, "wb") as out, open(path, "rb") as built:
        shutil.copyfileobj(built, out)
    os.chmod(tmp, 0o755)
    os.replace(tmp, dest)
    W.prune(os.path.join(cache, "bin"))
    return dest


ORACLE_CACHE = os.path.join(os.path.expanduser("~"), ".cache", "gaussian", "oracle-grammar")
_CARDS = {}


def card_data(sha, root=ROOT, fetch=True):
    """The card release `sha` is pinned to (crates/gx-front/src/ogram.rs TAG), in the fetch cache; fetched there with
    that commit's tools/cards/fetch.sh when missing. A day's merges can straddle a pin move, and a play built before
    it refuses the newer release (its SHA256SUMS pin). None when the pin cannot be read or fetched."""
    text = W.git("show", f"{sha}:crates/gx-front/src/ogram.rs", cwd=root)
    m = re.search(r'^pub const TAG: &str = "(.*)";', text, re.M)
    if not m:
        return None
    tag = m.group(1)
    if tag in _CARDS:
        return _CARDS[tag]
    dest = os.path.join(ORACLE_CACHE, tag)
    if not os.path.isfile(os.path.join(dest, "SHA256SUMS")) and fetch:
        tmp = tempfile.mkdtemp(prefix="drift-cards-")
        try:
            arch = subprocess.run(["git", "-C", root, "archive", sha, "tools/cards", "crates/gx-front/src/ogram.rs",
                                   "tools/spike/pins.toml"], capture_output=True, check=True).stdout
            subprocess.run(["tar", "-x", "-C", tmp], input=arch, check=True)
            env = {k: v for k, v in os.environ.items() if k not in ("GX_ORACLE_DIR", "GX_CARD_DATA")}
            subprocess.run(["bash", os.path.join(tmp, "tools", "cards", "fetch.sh")], env=env, capture_output=True)
        except (subprocess.CalledProcessError, OSError):
            pass
        finally:
            shutil.rmtree(tmp, ignore_errors=True)
    _CARDS[tag] = dest if os.path.isfile(os.path.join(dest, "SHA256SUMS")) else None
    return _CARDS[tag]


def play_at(binary, out, sha, jobs, root=ROOT):
    """widecheck's pull request corpus played by `binary` (built at `sha`) on `sha`'s own card release."""
    cards, old = card_data(sha, root), os.environ.get("GX_ORACLE_DIR")
    if cards:
        os.environ["GX_ORACLE_DIR"] = cards
    try:
        return W.run(binary, out, "pr", jobs=jobs, log=lambda *_: None)
    finally:
        if cards:
            if old is None:
                os.environ.pop("GX_ORACLE_DIR", None)
            else:
                os.environ["GX_ORACLE_DIR"] = old


def build_in(src, sha, jobs, root=ROOT):
    """play at `sha`, built incrementally in `src` (its own target/); the path is overwritten by the next build, so
    the caller plays it before building again. Returns (path, seconds)."""
    sync(src, sha, root)
    t0 = time.time()
    env = dict(os.environ, CARGO_TARGET_DIR=os.path.join(src, "target"),
               CARGO_BUILD_JOBS=os.environ.get("CARGO_BUILD_JOBS") or str(jobs))
    p = W.run_proc(["cargo", "build", "-q", "--profile", "fast", "-p", "gx-bench", "--bin", "play"], cwd=src, env=env,
                   text=True)
    if p.returncode:
        raise RuntimeError(f"cargo build at {sha[:10]} failed (exit {p.returncode}): {p.stderr.strip()[-300:]}")
    return os.path.join(src, "target", "fast", "play"), time.time() - t0


def chain(frm, to, src, records, cache=CACHE, jobs=None, deadline=None, root=ROOT, log=print, have=()):
    """Measures every first-parent merge after `frm` up to `to` not yet in `records` (JSON lines, appended as it
    goes, so a stopped chain resumes) nor in `have` (records from elsewhere). Returns the number measured."""
    jobs = jobs or W.default_jobs()
    # Real paths: cargo runs in src, and a source folder reached through a link breaks the lane list of older commits.
    src, cache = os.path.realpath(src), os.path.realpath(cache)
    done = {r["sha"] for r in have}
    if os.path.exists(records):
        with open(records) as f:
            done |= {json.loads(line)["sha"] for line in f if line.strip()}
    shas = first_parents(frm, to, root)
    prev, prev_key, prev_run, n = W.git("rev-parse", frm, cwd=root), None, None, 0
    os.makedirs(cache, exist_ok=True)
    work = tempfile.mkdtemp(prefix="widecheck-chain-", dir=cache)

    def get(sha, key):
        """(play at sha, build seconds): the box cache's when it has it (0 s), else built in src and published."""
        hit = cached(cache, key)
        if hit:
            return hit, 0.0
        path, secs = build_in(src, sha, jobs, root)
        publish(cache, key, path)
        return path, secs

    try:
        for sha in shas:
            if deadline is not None and time.time() > deadline:
                log(f"drift: deadline reached; {len([s for s in shas if s not in done])} merges left")
                break
            key = W.build_key(sha, root)
            prev_key = prev_key or W.build_key(prev, root)
            if sha in done:
                prev, prev_key, prev_run = sha, key, (prev_run if key == prev_key else None)
                continue
            if key == prev_key:
                rec = free_record(prev, sha, root)
            else:
                t0 = time.time()
                if prev_run is None:
                    b, bt = get(prev, prev_key)
                    log(f"drift: base {prev[:10]} built in {bt:.0f} s" if bt else f"drift: base {prev[:10]} from the box cache")
                    prev_run = play_at(b, os.path.join(work, "base"), prev, jobs, root)
                h, bt = get(sha, key)
                head_run = play_at(h, os.path.join(work, "head"), sha, jobs, root)
                rec = record(prev, sha, prev_run, head_run, root)
                prev_run = head_run
                log(f"drift: {sha[:10]} #{rec['pr']} {W.pct(rec['ratio']) if rec['ratio'] else 'n/a'} "
                    f"({rec['n_same']} same, {rec['n_changed']} changed; build {bt:.0f} s, total {time.time() - t0:.0f} s)")
            with open(records, "a") as f:
                f.write(json.dumps(rec, sort_keys=True) + "\n")
            n += 1
            prev, prev_key = sha, key
    finally:
        shutil.rmtree(work, ignore_errors=True)
    return n


def choose(data, pending, to, root=ROOT):
    """(ledger, "main" or "pending"): the open pins pull request's ledger when its last merge is newer than main's
    and on `to`'s first-parent line (yesterday's, not merged yet), else main's."""
    ledger = load(data)
    if pending and os.path.exists(pending):
        other = load(pending)
        last = ledger["merges"][-1]["sha"] if ledger["merges"] else None
        plast = other["merges"][-1]["sha"] if other["merges"] else None
        on_line = plast and subprocess.run(["git", "-C", root, "merge-base", "--is-ancestor", plast, to],
                                           capture_output=True).returncode == 0
        if on_line and plast != last and (last is None or last in {m["sha"] for m in other["merges"]}):
            return other, "pending"
    return ledger, "main"


def plan(ledger, to, per_shard=PER_SHARD, max_shards=MAX_SHARDS, root=ROOT, start=None):
    """The day's work: the first-parent merges after the ledger's last (an empty ledger: after `start`, else `to`'s
    parent) up to `to`, the ones that change `play`'s build inputs dealt in order into at most `max_shards`
    contiguous runs of at most `per_shard` each. A merge past that capacity is carried, with every merge after it:
    the plan (and so the ledger) ends before the first one."""
    last = ledger["merges"][-1]["sha"] if ledger["merges"] else W.git("rev-parse", start or f"{to}^1", cwd=root)
    shas = first_parents(last, to, root)
    keys, prev = [], W.build_key(last, root)
    for sha in shas:
        k = W.build_key(sha, root)
        keys.append(k != prev)
        prev = k
    builds = [i for i, b in enumerate(keys) if b]
    cap = per_shard * max_shards
    planned, over = builds[:cap], builds[cap:]
    end = over[0] - 1 if over else len(shas) - 1
    k = -(-len(planned) // per_shard) if planned else 0
    groups = [planned[len(planned) * g // k:len(planned) * (g + 1) // k] for g in range(k)]
    shards = []
    for g, grp in enumerate(groups):
        lo = 0 if g == 0 else grp[0]
        hi = groups[g + 1][0] - 1 if g + 1 < k else end
        shards.append({"shard": g + 1, "from": last if lo == 0 else shas[lo - 1], "to": shas[hi], "builds": len(grp),
                       "merges": hi - lo + 1})
    return {"from": last, "to": shas[end] if end >= 0 else last, "head": W.git("rev-parse", to, cwd=root),
            "merges": end + 1, "builds": len(planned), "capacity": cap, "per_shard": per_shard,
            "carried": shas[end + 1:], "carried_builds": len(over), "shards": shards,
            "matrix": {"include": [{"shard": s["shard"], "from": s["from"], "to": s["to"]} for s in shards]}}


def plan_text(pln):
    out = [f"drift: {pln['merges']} merges after `{pln['from'][:10]}` (the {pln.get('ledger', 'main')} ledger's last) up "
           f"to `{pln['to'][:10]}`: {pln['builds']} change play, dealt into {len(pln['shards'])} shards "
           f"(at most {pln['per_shard']} each)"]
    out += [f"drift: shard {s['shard']}: `{s['from'][:10]}`..`{s['to'][:10]}`, {s['merges']} merges, {s['builds']} builds"
            for s in pln["shards"]]
    if pln["carried"]:
        out.append(f"drift: OVER CAPACITY: {len(pln['carried'])} merges ({pln['carried_builds']} that change play) do not "
                   f"fit today's {pln['capacity']} and are carried to the next run, which measures them first: "
                   + " ".join(s[:10] for s in pln["carried"]))
    return "\n".join(out)


# ---- the ledger and the retro


def load(path):
    if path and os.path.exists(path):
        with open(path) as f:
            return json.load(f)
    return {"merges": [], "before": 1.0, "last_retro": None}


def save(ledger, path):
    """One merge a line, so a day's change is a block of added lines."""
    head = {k: v for k, v in ledger.items() if k != "merges"}
    lines = [json.dumps(m, sort_keys=True) for m in ledger["merges"]]
    text = "{" + ", ".join(f"{json.dumps(k)}: {json.dumps(v, sort_keys=True)}" for k, v in sorted(head.items()))
    text += ',\n "merges": [\n' + ",\n".join(lines) + "\n]}\n"
    with open(path, "w") as f:
        f.write(text)


def reference(path=REFERENCE):
    try:
        with open(path) as f:
            return json.load(f).get("commit") or None
    except FileNotFoundError:
        return None


def accepted(pr_info):
    """The rule id of an accepted rule cost, from the pull request's labels and body, else None."""
    if not pr_info or ACCEPTED_LABEL not in pr_info.get("labels", []):
        return None
    m = ACCEPTED_LINE.search(pr_info.get("body") or "")
    return m.group(1) if m else "(no rule id in the body)"


def extend(ledger, to, records, prs=None, root=ROOT, start=None):
    """Appends the first-parent merges after the ledger's last (an empty ledger: after `start`, else `to`'s parent)
    up to `to`, each from its record (or `not measured`). `prs` maps a pull request number to {"labels": [...],
    "body": ...}. Returns the merges added."""
    prs = prs or {}
    by_sha = {r["sha"]: r for r in records}
    last = (ledger["merges"][-1]["sha"] if ledger["merges"] else
            W.git("rev-parse", start or f"{to}^1", cwd=root))
    added = []
    prev = last
    for sha in first_parents(last, to, root):
        rec = by_sha.get(sha)
        if rec is None or rec.get("parent") != prev:
            if W.build_key(prev, root) == W.build_key(sha, root):
                rec = free_record(prev, sha, root)
            else:
                rec = dict(free_record(prev, sha, root), status="unmeasured", ratio=None, n_same=None,
                           why="no record (its shard failed or ran out of time)" if rec is None else
                           "its record was measured against another parent")
        rec = dict(rec, accepted=accepted(prs.get(rec.get("pr"))))
        ledger["merges"].append(rec)
        added.append(rec)
        prev = sha
    return added


def product(merges):
    p = 1.0
    for m in merges:
        if m.get("ratio") is not None:
            p *= m["ratio"]
    return p


def since(ledger, sha):
    """The merges after `sha` (all of them when `sha` is None or not in the ledger)."""
    shas = [m["sha"] for m in ledger["merges"]]
    if sha in shas:
        return ledger["merges"][shas.index(sha) + 1:]
    return list(ledger["merges"])  # also when `sha` is the first merge's parent (a ledger that starts there)


def why_through(m):
    """Why the per-pull-request check let a merge over +0.5% through."""
    if m.get("accepted"):
        return f"accepted rule cost ({m['accepted']})"
    if m["status"] != "measured":
        return f"not measured: {m.get('why') or m['status']}"
    if m.get("gate_flagged"):
        return "the check flagged it (report-only) and it merged"
    if m.get("n_same") is not None and m["n_changed"] >= m["n_same"]:
        return (f"play changed: {m['n_changed']} of {m['n_same'] + m['n_changed']} games re-dealt, so the check "
                "compared like for like over the rest and called the changed ones advisory")
    worst = max(m.get("decks", {}).items(), key=lambda kv: kv[1], default=("-", 1.0))
    return (f"under the threshold: corpus {W.pct(m['ratio'])} (flags over +{W.TOTAL:.0%}), worst deck {worst[0]} "
            f"{W.pct(worst[1])} (flags over +{W.DECK:.0%})")


def retro(ledger, ref, date, today_from, pln=None):
    """The retro's data: drift since the last retro and since the reference, and the merges since the last retro."""
    last = (ledger.get("last_retro") or {}).get("commit")
    window = since(ledger, last) if last else since(ledger, today_from)
    total = since(ledger, ref) if ref else list(ledger["merges"])
    measured = [m for m in window if m["status"] == "measured"]
    cost = sorted(measured, key=lambda m: -(m["ratio"] or 1))
    top = [m for m in cost if m["ratio"] > 1][:10]
    return {"date": date, "reference": ref, "last_retro": last, "head": ledger["merges"][-1]["sha"] if ledger["merges"] else None,
            "drift_since_last_retro": product(window) - 1, "drift_since_reference": product(total) * (1.0 if ref else ledger.get("before", 1.0)) - 1,
            "merges": len(window), "measured": len(measured),
            "same_build": sum(m["status"] == "same-build" for m in window),
            "unmeasured": [m["sha"] for m in window if m["status"] == "unmeasured"],
            "by_cost": [{k: m.get(k) for k in ("sha", "pr", "ratio", "n_same", "n_changed", "accepted", "worst")} for m in cost],
            "accepted": [{"sha": m["sha"], "pr": m["pr"], "ratio": m["ratio"], "rule": m["accepted"]}
                         for m in window if m.get("accepted")],
            "top": [{"sha": m["sha"], "pr": m["pr"], "ratio": m["ratio"], "worst": m["worst"][:1]} for m in top],
            "over": [{"sha": m["sha"], "pr": m["pr"], "ratio": m["ratio"], "why": why_through(m)}
                     for m in window if (m["ratio"] or 1) > 1 + RETRO_OVER or (m["status"] == "unmeasured")],
            "carried": list((pln or {}).get("carried") or []),
            "carried_builds": (pln or {}).get("carried_builds", 0),
            "capacity": (pln or {}).get("capacity")}


def pr_ref(m):
    return f"#{m['pr']}" if m.get("pr") else f"`{m['sha'][:10]}`"


def p3(r):
    return f"{(r - 1) * 100:+.3f}%"


def retro_md(r):
    """retro.md: what the day's merges cost, and what to look at first."""
    p = p3
    out = [f"# Drift retro, {r['date']}", "",
           f"Drift since the last retro (`{(r['last_retro'] or 'start')[:10]}`): **{p(1 + r['drift_since_last_retro'])}** over "
           f"{r['merges']} merges ({r['measured']} measured, {r['same_build']} with no build change, "
           f"{len(r['unmeasured'])} not measured"
           + (f"; {len(r['carried'])} more carried to the next run" if r.get("carried") else "") + "). Since the reference "
           f"`{(r['reference'] or 'none set')[:10]}`: **{p(1 + r['drift_since_reference'])}**.", "",
           "Each merge's figure is its exact instruction ratio, HEAD^1 to HEAD on main, over the fast, wide check's "
           "games whose play is the same on both sides (`tools/bench/drift.py`); multiplied in order, they give the "
           "drift. A merge not measured is left out of the product and listed below.", ""]
    if r["top"]:
        out += ["## Top contributors", "", "| merge | cost | the game that rose most | replay and profile |", "|---|--:|---|---|"]
        for m in r["top"]:
            g = m["worst"][0] if m["worst"] else None
            cmd = (f"`python3 -I tools/bench/widecheck.py ci --base {m['sha'][:10]}^1 --head {m['sha'][:10]}` builds "
                   f"both and prints `replay {g[0]} --bin PLAY [--callgrind]`") if g else "-"
            out.append(f"| {pr_ref(m)} | {p(m['ratio'])} | {f'{g[0]} {p(g[1])}' if g else '-'} | {cmd} |")
        out.append("")
    if r["over"]:
        out += ["## Why the pull request check let these through", ""]
        out += [f"- {pr_ref(m)} {p(m['ratio'])}: {m['why']}" for m in r["over"] if m["ratio"]]
        gone = [m for m in r["over"] if not m["ratio"]]
        if gone:  # their cost is unknown: one line, each is listed under Not measured
            whys = {}
            for m in gone:
                whys[m["why"]] = whys.get(m["why"], 0) + 1
            out.append(f"- {len(gone)} merge{'s' * (len(gone) != 1)} of unknown cost, not measured (each under Not measured): "
                       + "; ".join(f"{n} {w.removeprefix('not measured: ')}" for w, n in
                                   sorted(whys.items(), key=lambda kv: -kv[1])))
        out.append("")
    if r["accepted"]:
        out += ["## Accepted rule costs (counted in the drift)", ""]
        out += [f"- {pr_ref(m)} {p(m['ratio']) if m['ratio'] else 'n/a'}: rule {m['rule']}" for m in r["accepted"]]
        out.append("")
    out += ["<details>", f"<summary>Every measured merge since the last retro, dearest first ({len(r['by_cost'])})</summary>", "",
            "| merge | cost | games same / changed |", "|---|--:|--:|"]
    out += [f"| {pr_ref(m)} | {p(m['ratio'])} | {m['n_same']} / {m['n_changed']} |" for m in r["by_cost"]]
    out += ["", "</details>", ""]
    if r["unmeasured"]:
        out += [f"Not measured: {', '.join('`' + s[:10] + '`' for s in r['unmeasured'])}.", ""]
    if r.get("carried"):
        out += ["## Carried to the next run (over the day's capacity)", "",
                f"{len(r['carried'])} merges after `{r['head'][:10] if r['head'] else '-'}` "
                f"({r['carried_builds']} that change `play`) did not fit today's {r['capacity']} measurements; the ledger "
                "stops before them and the next run measures them first: "
                + ", ".join("`" + s[:10] + "`" for s in r["carried"]) + ".", ""]
    return "\n".join(out)


def page_section(ledger, ref, date):
    """The running total and the top 10 contributing merges since the reference, for docs/bench/deck-cost-drift.md."""
    total = since(ledger, ref) if ref else list(ledger["merges"])
    measured = [m for m in total if m["status"] == "measured"]
    top = sorted((m for m in measured if m["ratio"] > 1), key=lambda m: -m["ratio"])[:10]
    unmeasured = sum(m["status"] == "unmeasured" for m in total)
    head = total[-1]["sha"][:10] if total else "-"
    lines = [f"Measured at `{head}` on {date}: the chained drift since the reference `{(ref or 'none set')[:10]}` is "
             f"**{p3(product(total))}** over {len(total)} merges ({len(measured)} measured, {unmeasured} not measured "
             "and left out). Each merge's figure is its exact instruction ratio over the games whose play is the same "
             "(`tools/bench/drift.py`).", ""]
    if top:
        lines += ["<details>", "<summary>The 10 merges that cost most since the reference</summary>", "",
                  "| merge | cost | accepted rule cost |", "|---|--:|---|"]
        lines += [f"| {pr_ref(m)} | {p3(m['ratio'])} | {m.get('accepted') or ''} |" for m in top]
        lines += ["", "</details>"]
    return "\n".join(lines) + "\n"


def write_page(path, text):
    begin, end = "<!-- deck-cost-drift:begin (generated) -->", "<!-- deck-cost-drift:end -->"
    with open(path) as f:
        page = f.read()
    if begin not in page or end not in page:
        raise ValueError(f"{path} has no drift section markers")
    a, rest = page.split(begin, 1)
    with open(path, "w") as f:
        f.write(a + begin + "\n" + text + end + rest.split(end, 1)[1])


def fold(ledger, today, keep_days=KEEP_DAYS):
    """Merges older than `keep_days` fold into `before` (their product), so the file stays small."""
    cut = time.strftime("%Y-%m-%d", time.gmtime(time.mktime(time.strptime(today, "%Y-%m-%d")) - keep_days * 86400))
    old = [m for m in ledger["merges"] if m["date"][:10] < cut]
    if old:
        ledger["before"] = round(ledger.get("before", 1.0) * product(old), 9)
        ledger["merges"] = [m for m in ledger["merges"] if m["date"][:10] >= cut]


def read_records(paths):
    recs = []
    for p in paths or []:
        files = ([os.path.join(d, f) for d, _, fs in sorted(os.walk(p)) for f in sorted(fs)] if os.path.isdir(p)
                 else [p] if os.path.exists(p) else [])
        for fp in files:
            if not fp.endswith((".json", ".jsonl")):
                continue
            with open(fp) as f:
                text = f.read().strip()
            if not text:
                continue
            recs += [json.loads(line) for line in text.splitlines() if line.strip()] if fp.endswith(".jsonl") else [json.loads(text)]
    return recs


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    pl = sub.add_parser("plan", help="deal the merges since the ledger's last into the day's shards")
    pl.add_argument("--data", default=LEDGER)
    pl.add_argument("--pending", help="the open pins pull request's ledger: used when it is newer and on HEAD's line")
    pl.add_argument("--to", default="HEAD")
    pl.add_argument("--start", help="an empty ledger starts after this commit (default: the reference)")
    pl.add_argument("--per-shard", type=int, default=PER_SHARD)
    pl.add_argument("--max-shards", type=int, default=MAX_SHARDS)
    pl.add_argument("--reference", default=REFERENCE)
    pl.add_argument("--out", required=True, help="a directory for plan.json and ledger.json (the ledger the plan starts from)")
    pl.add_argument("--root", default=ROOT, help="the repository whose first-parent history is read")
    c = sub.add_parser("chain")
    c.add_argument("--from", dest="frm", required=True)
    c.add_argument("--to", default="HEAD")
    c.add_argument("--src", required=True, help="the source directory kept between runs (its target/ beside)")
    c.add_argument("--records", required=True)
    c.add_argument("--cache", default=CACHE)
    c.add_argument("--jobs", type=int)
    c.add_argument("--deadline", type=float)
    c.add_argument("--have", action="append", help="records measured elsewhere (a file or a directory): skipped")
    pr = sub.add_parser("prs", help="the pull requests of the merges after the ledger's last: labels and body")
    pr.add_argument("--data", default=LEDGER)
    pr.add_argument("--to", default="HEAD")
    pr.add_argument("--start")
    pr.add_argument("--repo", required=True, help="owner/name, for gh api")
    pr.add_argument("--out", required=True)
    lg = sub.add_parser("ledger")
    lg.add_argument("--data", default=LEDGER)
    lg.add_argument("--to", default="HEAD")
    lg.add_argument("--records", action="append", help="a record file, a JSON-lines file or a directory of them")
    lg.add_argument("--prs", help="JSON: pull request number -> {labels, body}")
    lg.add_argument("--plan", help="the day's plan.json: its end is the ledger's new end, its carried merges are listed")
    lg.add_argument("--retro", help="a directory for retro.md and retro.json")
    lg.add_argument("--page")
    lg.add_argument("--date", default=time.strftime("%Y-%m-%d", time.gmtime()))
    lg.add_argument("--reference", default=REFERENCE)
    lg.add_argument("--start", help="an empty ledger starts after this commit (default: the head's parent)")
    lg.add_argument("--root", default=ROOT, help="the repository whose first-parent history is read")
    a = ap.parse_args(argv)
    t0 = time.time()
    if W.threading.current_thread() is W.threading.main_thread():
        W.signal.signal(W.signal.SIGTERM, W.on_term)
    if a.cmd == "plan":
        ledger, which = choose(a.data, a.pending, a.to, a.root)
        pln = plan(ledger, a.to, a.per_shard, a.max_shards, a.root, start=a.start or reference(a.reference))
        pln["ledger"] = which
        os.makedirs(a.out, exist_ok=True)
        save(ledger, os.path.join(a.out, "ledger.json"))
        with open(os.path.join(a.out, "plan.json"), "w") as f:
            json.dump(pln, f, indent=1, sort_keys=True)
        print(plan_text(pln))
        return 0
    if a.cmd == "chain":
        os.makedirs(a.cache, exist_ok=True)
        chain(a.frm, a.to, a.src, a.records, a.cache, a.jobs, a.deadline and t0 + a.deadline,
              have=read_records(a.have))
        return 0
    if a.cmd == "prs":
        ledger = load(a.data)
        last = ledger["merges"][-1]["sha"] if ledger["merges"] else (a.start or f"{a.to}^1")
        out = {}
        for sha in first_parents(last, a.to):
            n = pr_number(sha)
            if n is None:
                continue
            p = subprocess.run(["gh", "api", f"repos/{a.repo}/pulls/{n}", "--jq", "{labels: [.labels[].name], body: .body}"],
                               capture_output=True, text=True)
            if p.returncode == 0 and p.stdout.strip():
                out[n] = json.loads(p.stdout)
        with open(a.out, "w") as f:
            json.dump(out, f, sort_keys=True)
        print(f"drift: {len(out)} pull requests read")
        return 0
    ledger = load(a.data)
    prs = {}
    if a.prs:
        with open(a.prs) as f:
            prs = {int(k): v for k, v in json.load(f).items()}
    pln = None
    if a.plan:
        with open(a.plan) as f:
            pln = json.load(f)
    ref = reference(a.reference)
    start = ledger["merges"][-1]["sha"] if ledger["merges"] else None
    added = extend(ledger, pln["to"] if pln else a.to, read_records(a.records), prs, root=a.root,
                   start=a.start or (pln or {}).get("from") or ref)
    fold(ledger, a.date)
    r = retro(ledger, ref, a.date, start or a.start or (pln or {}).get("from") or ref, pln)
    if ledger["merges"]:
        ledger["last_retro"] = {"commit": ledger["merges"][-1]["sha"], "date": a.date}
    save(ledger, a.data)
    if a.retro:
        os.makedirs(a.retro, exist_ok=True)
        with open(os.path.join(a.retro, "retro.json"), "w") as f:
            json.dump(r, f, indent=1, sort_keys=True)
        with open(os.path.join(a.retro, "retro.md"), "w") as f:
            f.write(retro_md(r))
    if a.page:
        write_page(a.page, page_section(ledger, ref, a.date))
    print(f"drift: {len(added)} merges added; since the last retro {W.pct(1 + r['drift_since_last_retro'])}, since "
          f"the reference {W.pct(1 + r['drift_since_reference'])}; {len(r['unmeasured'])} not measured"
          + (f"; {len(r['carried'])} carried to the next run (over the day's capacity)" if r["carried"] else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main())
