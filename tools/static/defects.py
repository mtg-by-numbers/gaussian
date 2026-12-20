#!/usr/bin/env python3
"""Monthly defect rate by pull request size: does the 1,000-line limit hold? Report only.

    python3 tools/static/defects.py [--ref REF] [--days N] [--since DATE] [--gh | --texts FILE] [--json]

Owner decision 2026-12-19 (D-SIZE-1219): pull requests may carry up to 1,000 production lines (warn
over 600). Once a month this report compares the pull requests over 750 production lines with the
rest: when their defect rate is twice the base rate or more, the limit goes back to 750.

The window is the DAYS (30) ending 72 hours before REF's (origin/main) last commit, so every pull
request in it has had its 72 hours, and starting no earlier than SINCE (2026-12-19, the decision:
before it the hook refused a branch over 750 lines unless exempt, so those are not the population). A
merged pull request is a first-parent commit of REF whose subject ends `(#N)`; its production lines
are tools/orch/prsize.py's (the hook's definition). Its text is its squash commit's message and, with
`--gh` (`gh pr list`) or `--texts` (that command's JSON: number, title, body), its title and body: a
squash message often cuts the body, so without them the counts are a lower bound and say so. It is
bad when the text of a later pull request on REF

  reverts it    a `Revert ...` subject naming #N, or `This reverts commit <its sha>`;
  breaks main   says main or the gate was red since #N, or that #N broke main;
  fixes it      within 72 hours of its merge, says it fixes, reverts or regresses #N.

These are the 2026-12-18 pull request size audit's definitions (its fix-up rule was about 80%
precise). The base is the pull requests with 1 to 750 production lines; those
with none (docs, pins, scenarios, tools) are counted apart. Verdicts: BACK-TO-750 (the ratio is 2 or
more), HOLD, or TOO-FEW (under 20 pull requests over 750, or no bad pull request in the base: no
ratio to judge). Intervals are 95% Wilson. Always exits 0.
"""
import argparse
import calendar
import json
import math
import os
import re
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "tools", "orch"))
import prsize  # noqa: E402

H72 = 72 * 3600
SPLIT, RATIO, MIN_OVER = 750, 2.0, 20
BUCKETS = ((1, 150), (151, 500), (501, 750), (751, 1000), (1001, None))
PR_RE = re.compile(r"\(#(\d+)\)\s*$")
N_ = r"#(\d+)"
RED = re.compile(r"(?:red|broke|broken|breaks|failing|fails)[^.\n]{0,60}?since #(\d+)|"
                 r"(?:main|gate)[^.\n]{0,40}?(?:red|broken)[^.\n]{0,40}?#(\d+)|"
                 r"#(\d+)[^.\n]{0,40}?(?:broke|turned) main", re.I)
FIX = [re.compile(p, re.I) for p in (
    r"\b(?:fix(?:es|ing)?|repairs?|corrects?|undoes|reverts?|reverting)\b(?!\s+(?:by|in)\b)[^.\n]{0,50}?" + N_,
    N_ + r"[^.\n]{0,60}?\b(?:broke|broken|regress(?:ed|ion)|introduced|caused|missed|forgot|left out)\b",
    r"\b(?:regress(?:ion|ed)|broken|broke|bug|red|failing|fails)\b[^.\n]{0,30}?\b(?:from|since|by|in|after|of)\s+"
    + N_)]
REVERTS_SHA = re.compile(r"This reverts commit ([0-9a-f]{7,40})")


def git(root, *args):
    r = subprocess.run(["git", "-c", "core.quotepath=false", *args], cwd=root, capture_output=True, text=True)
    if r.returncode:
        raise RuntimeError(f"git {' '.join(args[:2])}: {(r.stderr.strip().splitlines() or [''])[0]}")
    return r.stdout


def commits(root, ref, since):
    """[{pr, sha, time, subject, text}] for REF's first-parent commits since the epoch SINCE, oldest first."""
    out = git(root, "log", ref, "--first-parent", "--reverse", f"--since={since}", "--format=\x01%H\x02%ct\x02%B")
    rows = []
    for blk in out.split("\x01")[1:]:
        sha, t, text = blk.split("\x02", 2)
        subject = text.split("\n", 1)[0]
        m = PR_RE.search(subject)
        rows.append({"pr": int(m.group(1)) if m else None, "sha": sha, "time": int(t), "subject": subject,
                     "text": text})
    return rows


def gh_texts(root, n):
    """{pr: title and body} for the N most recently created merged pull requests, from `gh pr list`."""
    out = subprocess.run(["gh", "pr", "list", "--state", "merged", "--limit", str(n), "--json", "number,title,body"],
                         cwd=root, capture_output=True, text=True)
    if out.returncode:
        raise RuntimeError(f"gh pr list: {(out.stderr.strip().splitlines() or [''])[0]}")
    return {p["number"]: f"{p['title']}\n\n{p['body'] or ''}" for p in json.loads(out.stdout)}


def named(rx, text):
    return {int(next(x for x in g if x)) if isinstance(g, tuple) else int(g) for g in rx.findall(text)}


def outcomes(rows):
    """{pr: {"reverted": by, "red": by, "fix72": by}} over every commit; `by` is the naming PR or sha."""
    by_pr = {r["pr"]: r for r in rows if r["pr"]}
    by_sha = {r["sha"]: r["pr"] for r in rows if r["pr"]}
    bad = {}

    def mark(k, kind, who):
        if k in by_pr and k != who:
            bad.setdefault(k, {}).setdefault(kind, who or "")

    for q in rows:
        who, text = q["pr"], q["text"]
        if re.match(r"\s*revert", q["subject"], re.I):
            for k in named(re.compile(N_), q["subject"]):
                mark(k, "reverted", who)
        for sha in REVERTS_SHA.findall(text):
            for full, k in by_sha.items():
                if full.startswith(sha):
                    mark(k, "reverted", who)
        for k in named(RED, text):
            mark(k, "red", who)
        part = {int(x) for x in re.findall(r"Part of #(\d+)", text)}
        for rx in FIX:
            for k in named(rx, text) - part:
                if k in by_pr and 0 < q["time"] - by_pr[k]["time"] <= H72:
                    mark(k, "fix72", who)
    return bad


def wilson(k, n, z=1.96):
    if not n:
        return 0.0, 0.0
    p, d = k / n, 1 + z * z / n
    c, h = (p + z * z / (2 * n)) / d, z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return max(0.0, c - h), min(1.0, c + h)


def group(prs, lo, hi):
    s = [p for p in prs if p["prod"] >= lo and (hi is None or p["prod"] <= hi)]
    k = sum(bool(p["bad"]) for p in s)
    lo_ci, hi_ci = wilson(k, len(s))
    return {"from": lo, "to": hi, "prs": len(s), "bad": k, "rate": k / len(s) if s else 0.0,
            "ci": [round(lo_ci, 4), round(hi_ci, 4)]}


def judge(over, base, ratio=RATIO, min_over=MIN_OVER):
    """(verdict, ratio or None) for the group over the split against the base."""
    if over["prs"] < min_over or not base["bad"]:
        return "TOO-FEW", None
    r = over["rate"] / base["rate"]
    return ("BACK-TO-750" if r >= ratio else "HOLD"), round(r, 2)


def report(root, ref, days, since=0, texts=None, measure=prsize.measure, jobs=4):
    """TEXTS: {pr: title and body}, or a function of how many to fetch that returns them."""
    end = int(git(root, "show", "-s", "--format=%ct", ref).strip()) - H72
    start = max(end - days * 86400, since)
    rows = commits(root, ref, start)
    if callable(texts):
        try:
            texts = texts(len(rows) + 500)  # merged later but opened before the window: the margin
        except (OSError, ValueError, KeyError, RuntimeError) as e:
            print(f"defects: no PR texts ({str(e).strip()[:160]}); reading commit messages only")
            texts = None
    for r in rows:
        r["text"] += "\n" + (texts or {}).get(r["pr"], "")
    bad = outcomes(rows)
    mine = [r for r in rows if r["pr"] and r["time"] <= end]
    with ThreadPoolExecutor(max(1, jobs)) as ex:  # git processes: the threads only wait
        sizes = list(ex.map(lambda r: measure(f"{r['sha']}^", r["sha"], cwd=root), mine))
    prs = [{"pr": r["pr"], "prod": prod, "total": total, "bad": bad.get(r["pr"], {})}
           for r, (prod, total) in zip(mine, sizes)]
    base, over = group(prs, 1, SPLIT), group(prs, SPLIT + 1, None)
    verdict, ratio = judge(over, base)
    return {"ref": ref, "days": days, "from": start, "to": end, "texts": "commits" if texts is None else "pull requests",
            "prs": len(prs), "no_production": group(prs, 0, 0),
            "buckets": [group(prs, lo, hi) for lo, hi in BUCKETS], "base": base, "over": over,
            "ratio": ratio, "verdict": verdict,
            "bad": sorted(({"pr": p["pr"], "prod": p["prod"], **p["bad"]} for p in prs if p["bad"]),
                          key=lambda b: b["pr"])}


def fmt(g):
    name = f"{g['from']}+" if g["to"] is None else f"{g['from']}-{g['to']}"
    lo, hi = g["ci"]
    return (f"{name:>9} production lines: {g['bad']:3} bad of {g['prs']:5} PRs  {100 * g['rate']:5.1f}%"
            f"  (95% {100 * lo:.1f}-{100 * hi:.1f})")


def render(res):
    day = lambda t: time.strftime("%Y-%m-%d %H:%MZ", time.gmtime(t))
    lines = [f"defects: {res['prs']} PRs merged on {res['ref']} from {day(res['from'])} to {day(res['to'])} (72 h before "
             "its last commit); bad = reverted, named as breaking main, or named by a fix within 72 h"]
    if res["texts"] == "commits":
        lines.append("defects: texts from squash commit messages only, which often cut the body: a lower bound "
                     "(run with --gh)")
    lines += [fmt(g) for g in res["buckets"]]
    n = res["no_production"]
    lines.append(f"defects: {n['prs']} PRs with no production lines, {n['bad']} bad (not in the base)")
    for b in res["bad"]:
        how = ", ".join(f"{k} by {'#' if isinstance(v, int) else ''}{v}" for k, v in b.items() if k not in ("pr", "prod"))
        lines.append(f"bad #{b['pr']} ({b['prod']} production lines): {how}")
    base, over = res["base"], res["over"]
    ratio = "no ratio" if res["ratio"] is None else f"ratio {res['ratio']}"
    lines.append(f"defects: {res['verdict']}: over {SPLIT} {100 * over['rate']:.1f}% ({over['bad']} of {over['prs']}), "
                 f"base 1-{SPLIT} {100 * base['rate']:.1f}% ({base['bad']} of {base['prs']}), {ratio}; "
                 f"at {RATIO:g}x the limit goes back to {SPLIT} (D-SIZE-1219)"
                 + (f"; needs {MIN_OVER}+ PRs over {SPLIT} and a bad PR in the base" if res["ratio"] is None else ""))
    return "\n".join(lines)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--ref", default="origin/main")
    ap.add_argument("--days", type=int, default=30)
    ap.add_argument("--since", default="2026-12-19", help="no PR merged before this UTC date (D-SIZE-1219)")
    ap.add_argument("--gh", action="store_true", help="read the PRs' titles and bodies with `gh pr list`")
    ap.add_argument("--texts", help="`gh pr list --json number,title,body` output to read them from")
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--root", default=ROOT)
    a = ap.parse_args(argv)
    since = calendar.timegm(time.strptime(a.since, "%Y-%m-%d"))
    texts = (lambda n: gh_texts(a.root, n)) if a.gh else None
    if a.texts:
        try:
            with open(a.texts) as f:
                texts = {p["number"]: f"{p['title']}\n\n{p['body'] or ''}" for p in json.load(f)}
        except (OSError, ValueError, KeyError) as e:
            print(f"defects: no PR texts ({str(e).strip()[:160]}); reading commit messages only")
    try:
        res = report(a.root, a.ref, a.days, since, texts, jobs=int(os.environ.get("GX_JOBS") or 4))
    except (RuntimeError, subprocess.CalledProcessError) as e:
        print(f"defects: skipped ({str(e).strip()[:160]})")
        return 0
    print(json.dumps(res, indent=2) if a.json else render(res))
    return 0


if __name__ == "__main__":
    sys.exit(main())
