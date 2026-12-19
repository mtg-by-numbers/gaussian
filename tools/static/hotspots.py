#!/usr/bin/env python3
"""Hot-spot report: the .rs files that many merged pull requests touch or that conflict. Report only.

    python3 tools/static/hotspots.py [--ref REF] [--days N] [--fetch] [--json]

Owner decision 2026-12-19 (D-SIZE-1219): file length alone is a warning (ratchet.py, headroom.py);
a hot spot is what gets split or restructured. Over the DAYS (14) before REF's (origin/main) last
commit, a crates/**/*.rs file is

  HOT    when 40 or more merged pull requests touched it, or it had 3 or more conflicting main merges;
  WATCH  when 20 or more did, or it had 2 or more.

A merged pull request is a first-parent commit of REF whose subject ends `(#N)`. A conflicting
main merge is a merge commit on the pull request's branch (`refs/pull/N/head`) whose two parents
conflict on the file when merged again (`git merge-tree`). A rebased, force-pushed branch leaves no
trace, so conflicts are a lower bound; `--fetch` fetches the window's branch heads first, and
without them the report judges on touches alone and says so. A file whose code is mostly a list
(`mod`/`use` lines, enum variants, table rows) is marked `registry`: its fix is structural (one
entry per file, sorted or distributed registration), not a split by length. Always exits 0.
Evidence and the thresholds' out-of-sample scoring: the 2026-12-18 PR-size audit behind D-SIZE-1219.
"""
import argparse
import json
import os
import re
import subprocess
import sys
from collections import Counter

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
HOT = (40, 3)
WATCH = (20, 2)
PR_RE = re.compile(r"\(#(\d+)\)\s*$")
LIST_LINE = re.compile(r"^(pub(\([\w:]+\))?\s+)?(mod|use)\s[^{]*;$|^[\w:\"'(\[&-].*,$")


def git(root, *args, ok=(0,)):
    r = subprocess.run(["git", "-c", "core.quotepath=false", *args], cwd=root, capture_output=True, text=True)
    if r.returncode not in ok:
        raise RuntimeError(f"git {' '.join(args[:2])}: {(r.stderr.strip().splitlines() or [''])[0]}")
    return r


def is_target(path):
    return path.startswith("crates/") and path.endswith(".rs")


def merged_prs(root, ref, days):
    """[(pr, sha, files)] for REF's first-parent squash commits in the DAYS before its last commit."""
    end = int(git(root, "show", "-s", "--format=%ct", ref).stdout.strip())
    out = git(root, "log", ref, "--first-parent", "--no-renames", "--name-only",
              f"--since={end - days * 86400}", "--format=\x01%H\x02%s").stdout
    rows = []
    for blk in out.split("\x01")[1:]:
        head, *files = blk.strip("\n").split("\n")
        sha, subject = head.split("\x02", 1)
        m = PR_RE.search(subject)
        if m:
            rows.append((int(m.group(1)), sha, [f for f in files if f]))
    return rows


def fetch_heads(root, prs, remote="origin"):
    """Fetch refs/pull/N/head for each PR, in batches; returns the number of batches that failed."""
    failed, prs = 0, sorted(prs)
    for i in range(0, len(prs), 200):
        specs = [f"+refs/pull/{n}/head:refs/pull/{n}/head" for n in prs[i:i + 200]]
        failed += git(root, "fetch", "-q", "--no-tags", remote, *specs, ok=(0, 1, 128)).returncode != 0
    return failed


def conflicts(root, rows):
    """(Counter file -> conflicting merges, PR branches found)."""
    have = set(git(root, "for-each-ref", "--format=%(refname)", "refs/pull/").stdout.split())
    count, found = Counter(), 0
    for pr, sha, _ in rows:
        ref = f"refs/pull/{pr}/head"
        if ref not in have:
            continue
        found += 1
        merges = git(root, "rev-list", "--merges", "--parents", ref, f"^{sha}^").stdout.split("\n")
        for line in filter(None, merges):
            p1, p2 = line.split()[1:3]
            r = git(root, "merge-tree", "--write-tree", "--name-only", "--no-messages", p1, p2, ok=(0, 1))
            if r.returncode == 1:
                count.update({f for f in r.stdout.split("\n")[1:] if is_target(f)})
    return count, found


def registry_like(text):
    """True when most code lines are list entries: `mod`/`use` lines, enum variants, table rows."""
    code = [l.strip() for l in text.split("\n")]
    code = [l for l in code if l and not l.startswith(("//", "#[", "#!", "}", "{", ")", "]"))]
    return len(code) >= 20 and sum(bool(LIST_LINE.match(l)) for l in code) * 2 >= len(code)


def classify(touched, conf, hot=HOT, watch=WATCH):
    """[(level, path, prs, conflicts)], HOT then WATCH, most touched first."""
    out = []
    for f in set(touched) | set(conf):
        t, c = touched.get(f, 0), conf.get(f, 0)
        level = "HOT" if t >= hot[0] or c >= hot[1] else "WATCH" if t >= watch[0] or c >= watch[1] else None
        if level:
            out.append((level, f, t, c))
    return sorted(out, key=lambda r: (r[0] != "HOT", -r[2], -r[3], r[1]))


def report(root, ref, days, fetch=False, hot=HOT, watch=WATCH):
    rows = merged_prs(root, ref, days)
    if fetch and rows and fetch_heads(root, [pr for pr, _, _ in rows]):
        print("hotspots: some branch heads could not be fetched", file=sys.stderr)
    touched = Counter(f for _, _, files in rows for f in set(files) if is_target(f))
    conf, found = conflicts(root, rows)
    files = []
    for level, f, t, c in classify(touched, conf, hot, watch):
        text = git(root, "show", f"{ref}:{f}", ok=(0, 128)).stdout
        files.append({"level": level, "path": f, "prs": t, "conflicts": c, "lines": text.count("\n"),
                      "registry": registry_like(text), "exists": bool(text)})
    return {"ref": ref, "days": days, "prs": len(rows), "branches": found, "hot": hot, "watch": watch, "files": files}


def render(res):
    lines = [f"hotspots: {res['prs']} merged PRs in the {res['days']} days to {res['ref']}; "
             f"conflicts read from {res['branches']} of their branches"
             + ("" if res["branches"] else " (none found: run with --fetch; judged on touches alone)")]
    for f in res["files"]:
        if not f["exists"]:
            continue
        note = "  registry: a structural fix, not a split" if f["registry"] else ""
        lines.append(f"{f['level']:5} {f['prs']:4} PRs {f['conflicts']:3} conflicts {f['lines']:5} lines  {f['path']}{note}")
    hot = sum(f["level"] == "HOT" and f["exists"] for f in res["files"])
    watch = sum(f["level"] == "WATCH" and f["exists"] for f in res["files"])
    (hp, hc), (wp, wc) = res["hot"], res["watch"]
    lines.append(f"hotspots: {hot} hot ({hp}+ PRs or {hc}+ conflicts: split or restructure), "
                 f"{watch} on the watch list ({wp}+ PRs or {wc}+ conflicts)")
    return "\n".join(lines)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--ref", default="origin/main")
    ap.add_argument("--days", type=int, default=14)
    ap.add_argument("--fetch", action="store_true", help="fetch the window's refs/pull/N/head first")
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--root", default=ROOT)
    a = ap.parse_args(argv)
    try:
        res = report(a.root, a.ref, a.days, a.fetch)
    except RuntimeError as e:
        print(f"hotspots: skipped ({e})")
        return 0
    print(json.dumps(res, indent=2) if a.json else render(res))
    return 0


if __name__ == "__main__":
    sys.exit(main())
