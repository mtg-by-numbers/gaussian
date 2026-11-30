"""Grade pairs of pull requests: can landing one change the other's result?

    python3 tools/ci/intersect.py [--base origin/main] [--refs] [--plan K] [--json OUT] A B C ...

A B C are pull request numbers in queue order (head and files from `gh pr view N --json
headRefOid,files` and `git fetch origin pull/N/head`, read-only), or with `--refs` local git refs.
Each ordered pair (earlier, later) gets the strongest grade that applies:

  TEXTUAL  `git merge-tree --write-tree --merge-base BASE EARLIER LATER` reports a conflict
  SHARED   no conflict, but both diffs (BASE...head) touch one path that matches a glob of
           tools/ci/plan.json "shared" (census pins, ratchet baselines, doc indexes)
  CRATE    neither, and the crates each one affects (tools/ci/scope.py) overlap

and no line when they share nothing. Output: `GRADE EARLIER LATER detail` per graded pair, then
`intersect: N pull requests, T textual, S shared, C crate pairs`. `--plan K` then prints batches of
at most K, first-fit in the given order, none holding a TEXTUAL pair. Exit 1 when any pair is
TEXTUAL, 2 on a usage error, else 0.
"""
import argparse
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import scope  # noqa: E402

PLAN = os.path.join(HERE, "plan.json")


def load_plan(path=PLAN):
    with open(path) as fh:
        return json.load(fh)


def shared_paths(files_a, files_b, globs):
    """Paths both changes touch that match a shared glob, sorted."""
    both = set(files_a) & set(files_b)
    return sorted(p for p in both if any(scope.glob_match(g, p) for g in globs))


def grade_pair(a, b, conflict, model, globs):
    """(grade, detail dict) for earlier `a` and later `b`, or None. Each is {"id", "files"}.
    `conflict(a, b)` returns the conflicted paths (empty when the two merge cleanly)."""
    bad = conflict(a, b)
    if bad:
        return "TEXTUAL", {"paths": sorted(bad)}
    sh = shared_paths(a["files"], b["files"], globs)
    if sh:
        return "SHARED", {"paths": sh}
    both = sorted(set(scope.affected(a["files"], model)) & set(scope.affected(b["files"], model)))
    if both:
        return "CRATE", {"crates": both}
    return None


def grade_all(prs, conflict, model, globs):
    """One row per graded ordered pair: {"grade", "earlier", "later", ...detail}."""
    rows = []
    for i, a in enumerate(prs):
        for b in prs[i + 1:]:
            g = grade_pair(a, b, conflict, model, globs)
            if g:
                rows.append(dict(g[1], grade=g[0], earlier=a["id"], later=b["id"]))
    return rows


def summary(n, rows):
    count = lambda g: sum(1 for r in rows if r["grade"] == g)  # noqa: E731
    return f"intersect: {n} pull requests, {count('TEXTUAL')} textual, {count('SHARED')} shared, {count('CRATE')} crate pairs"


def line(r):
    if r["grade"] == "CRATE":
        detail = f"{len(r['crates'])} {','.join(r['crates'])}"
    else:
        detail = ",".join(r["paths"])
    return f"{r['grade']} {r['earlier']} {r['later']} {detail}"


def plan_batches(ids, rows, k):
    """First-fit batches of at most `k`, in the given order, none holding a TEXTUAL pair."""
    partners = {i: set() for i in ids}
    for r in rows:
        if r["grade"] == "TEXTUAL":
            partners[r["earlier"]].add(r["later"])
            partners[r["later"]].add(r["earlier"])
    batches = []
    for i in ids:
        for b in batches:
            if len(b) < k and not (partners[i] & set(b)):
                b.append(i)
                break
        else:
            batches.append([i])
    return batches


# ---- git and gh (read-only) ----------------------------------------------------------------

def _run(cmd, cwd):
    return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)


def merge_conflicts(base, a_ref, b_ref, cwd=ROOT):
    """Conflicted paths of merging `b_ref` onto `a_ref` over `base`; [] when clean. Raises on a git error.

    Every ref is checked first, and a conflict is believed only when git also printed the merged
    tree: an older git answers a bad ref with the same exit status as a conflict."""
    for ref in (base, a_ref, b_ref):
        if _run(["git", "rev-parse", "--verify", "--quiet", ref + "^{commit}"], cwd).returncode != 0:
            raise RuntimeError(f"git merge-tree {a_ref} {b_ref}: {ref} is not a commit")
    p = _run(["git", "merge-tree", "--write-tree", "--name-only", "--merge-base", base, a_ref, b_ref], cwd)
    if p.returncode == 0:
        return []
    lines = p.stdout.splitlines()
    if p.returncode != 1 or not lines or not re.fullmatch(r"[0-9a-f]{40,64}", lines[0].strip()):
        raise RuntimeError(f"git merge-tree {a_ref} {b_ref}: {(p.stderr or p.stdout).strip()[-200:]}")
    out = []
    for ln in lines[1:]:
        if not ln.strip():
            break
        out.append(ln)
    return out or ["(conflict)"]


def ref_files(base, ref, cwd=ROOT):
    p = _run(["git", "diff", "--name-only", "--no-renames", f"{base}...{ref}"], cwd)
    if p.returncode != 0:
        raise RuntimeError(f"git diff {base}...{ref}: {p.stderr.strip()[-200:]}")
    return [ln for ln in p.stdout.splitlines() if ln]


def load_prs(args, base, refs, cwd=ROOT):
    """[{"id", "ref", "files"}] for the arguments, in order."""
    prs = []
    for arg in args:
        if refs:
            prs.append({"id": arg, "ref": arg, "files": ref_files(base, arg, cwd)})
            continue
        p = _run(["gh", "pr", "view", arg, "--json", "headRefOid,files"], cwd)
        if p.returncode != 0:
            raise RuntimeError(f"gh pr view {arg}: {p.stderr.strip()[-200:]}")
        doc = json.loads(p.stdout)
        f = _run(["git", "fetch", "-q", "origin", f"pull/{arg}/head"], cwd)
        if f.returncode != 0:
            raise RuntimeError(f"git fetch pull/{arg}/head: {f.stderr.strip()[-200:]}")
        prs.append({"id": arg, "ref": doc["headRefOid"], "files": [x["path"] for x in doc["files"]]})
    return prs


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("prs", nargs="+", help="pull request numbers (or refs with --refs), in queue order")
    ap.add_argument("--base", default="origin/main")
    ap.add_argument("--refs", action="store_true", help="the arguments are local git refs; no network")
    ap.add_argument("--plan", type=int, metavar="K", help="print batches of at most K")
    ap.add_argument("--json", metavar="OUT", help="also write the result as JSON")
    ap.add_argument("--root", default=ROOT, help=argparse.SUPPRESS)
    a = ap.parse_args(argv)
    if a.plan is not None and a.plan < 1:
        ap.error("--plan K needs K >= 1")
    if len(set(a.prs)) != len(a.prs):
        ap.error("a pull request is listed twice")
    globs = load_plan()["shared"]
    try:
        prs = load_prs(a.prs, a.base, a.refs, a.root)
        model = scope.build(scope.paths.load_meta(a.root), a.root)
        by_id = {p["id"]: p for p in prs}
        conflict = lambda x, y: merge_conflicts(a.base, by_id[x["id"]]["ref"], by_id[y["id"]]["ref"], a.root)  # noqa: E731
        rows = grade_all(prs, conflict, model, globs)
    except RuntimeError as e:
        print(f"intersect: {e}", file=sys.stderr)
        return 2
    for r in rows:
        print(line(r))
    print(summary(len(prs), rows))
    batches = plan_batches([p["id"] for p in prs], rows, a.plan) if a.plan else None
    for n, b in enumerate(batches or [], 1):
        print(f"batch {n}: {' '.join(b)}")
    if a.json:
        with open(a.json, "w") as fh:
            json.dump({"prs": [{"id": p["id"], "files": len(p["files"])} for p in prs], "pairs": rows,
                       "summary": summary(len(prs), rows), "batches": batches}, fh, indent=1, sort_keys=True)
            fh.write("\n")
    return 1 if any(r["grade"] == "TEXTUAL" for r in rows) else 0


if __name__ == "__main__":
    sys.exit(main())
