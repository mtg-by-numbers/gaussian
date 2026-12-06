#!/usr/bin/env python3
"""A pull request that touches a path the gated bench rows read needs the label `benched=true`.

    python3 tools/ci/benched.py --base REF [--head-ref BRANCH] [--labels a,b]
    python3 tools/ci/benched.py --list          # the benched paths, one per line

The pull request set does not run the bench (`tools/gate.sh --group bench` is the queue's), so a
change to what the bench reads can land and turn main's full gate red (#2707: +3.2% on legal@4 and
legal@8). The author runs the bench on the head and says so with the label.

The paths are derived, never listed by hand: the crates `gx-bench` builds (its path dependencies,
read from the crates' Cargo.toml files, so no cargo is needed), the generator's inputs (`tools/gen/`,
the layout and spec TOMLs `docs/hld/layouts/` and `docs/hld/spec/*.toml`) and the workspace manifests.
`tools/bench/gate-rows.json` names the gated rows; every one runs in the `gx-bench` binary, so the
crate closure covers them all (test_benched.py checks it). Tests, markdown and the bench tools are not
read by a count and are left out.

A pull request passes when it changes no such path, carries the label, or is the pins bot's branch
`bot/pins`. The labels are read live (`gh api`, GH_TOKEN, GITHUB_REPOSITORY, the number from
GITHUB_REF) and joined with the event's (GX_PR_LABELS), so adding the label and re-running the failed
job passes. The gate runs this step on the pull request set only: in a merge group and on main's full
gate the bench itself runs. Outside a pull request the labels are unknown: a warning, exit 0.
"""
import argparse
import fnmatch
import json
import os
import subprocess
import sys
import tomllib

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import diffbase  # noqa: E402
from lanes import live_labels  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
LABEL = "benched=true"
BOT_BRANCH = "bot/pins"
TARGET = "gx-bench"
# Inputs outside the crates. A trailing `/` is a directory, anything else an fnmatch glob.
EXTRA = (
    "Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/",
    "tools/gen/", "alloc/signoffs.toml",
    "docs/hld/layouts/", "docs/hld/spec/*.toml",
)
# Under a benched crate, these cannot move a count (the measured binary has no tests or prose).
NOT_READ = ("*/tests/*", "*.md")


def crate_dirs(root=ROOT, target=TARGET):
    """`crates/<name>/` of `target` and of every path dependency it reaches, from the Cargo.toml files."""
    seen, todo = set(), [target]
    while todo:
        name = todo.pop()
        if name in seen:
            continue
        seen.add(name)
        with open(os.path.join(root, "crates", name, "Cargo.toml"), "rb") as fh:
            doc = tomllib.load(fh)
        tables = [doc.get(k, {}) for k in ("dependencies", "dev-dependencies", "build-dependencies")]
        for tg in doc.get("target", {}).values():
            tables += [v for v in tg.values() if isinstance(v, dict)]
        for t in tables:
            for dep in t.values():
                if isinstance(dep, dict) and dep.get("path", "").startswith("../"):
                    todo.append(os.path.basename(os.path.normpath(dep["path"])))
    return ["crates/%s/" % n for n in sorted(seen)]


def prefixes(root=ROOT):
    return crate_dirs(root) + list(EXTRA)


def benched(path, prefs):
    """Does a changed path fall under a benched prefix and not under NOT_READ."""
    for q in prefs:
        hit = path.startswith(q) if q.endswith("/") else fnmatch.fnmatchcase(path, q)
        if hit:
            return not (q.startswith("crates/") and any(fnmatch.fnmatchcase(path, g) for g in NOT_READ))
    return False


def hits(paths, prefs):
    return sorted(p for p in paths if benched(p, prefs))


def instructions(paths):
    return [
        "benched: %d benched path%s changed without the label %s. Do this:"
        % (len(paths), "" if len(paths) == 1 else "s", LABEL),
        "benched:   1. on this pull request's head run `tools/gate.sh --group bench` (or `python3 tools/bench/regress.py`)",
        "benched:   2. paste the rows over +0.1% into the pull request body (or the line `all <= +0.1%`)",
        "benched:   3. add the label %s" % LABEL,
        "benched:   4. re-run the failed job (the labels are read live)",
    ]


def main(argv=None, env=None):
    env = os.environ if env is None else env
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--base", help="the commit the change builds on")
    ap.add_argument("--head-ref", help="the pull request's head branch (default GITHUB_HEAD_REF, else the current branch)")
    ap.add_argument("--labels", help="comma-separated labels (default: read from the pull request)")
    ap.add_argument("--list", action="store_true", help="print the benched paths and exit")
    a = ap.parse_args(argv)
    prefs = prefixes()
    if a.list:
        print("\n".join(prefs))
        return 0
    if not a.base:
        ap.error("--base is required")
    head_ref = a.head_ref or env.get("GITHUB_HEAD_REF") or subprocess.run(
        ["git", "rev-parse", "--abbrev-ref", "HEAD"], capture_output=True, text=True).stdout.strip()
    if head_ref == BOT_BRANCH:
        print("benched: ok, %s is the pins bot's branch" % BOT_BRANCH)
        return 0
    since, note = diffbase.diff_base(a.base)
    if note:
        print(note)
    diff = subprocess.run(["git", "diff", "--name-only", "--no-renames", since, "HEAD"],
                          capture_output=True, text=True)
    if diff.returncode != 0:
        print("benched: cannot read the diff since %s: %s" % (since, diff.stderr.strip()))
        return 1
    bad = hits([p for p in diff.stdout.splitlines() if p], prefs)
    if not bad:
        print("benched: ok, %s touches no path the bench reads" % head_ref)
        return 0
    known = True
    if a.labels is not None:
        labels = [l for l in a.labels.split(",") if l]
    else:
        live = live_labels(env)
        event = json.loads(env.get("GX_PR_LABELS") or "null")
        known = live is not None or event is not None
        labels = sorted(set(live or []) | set(event or []))
    if LABEL in labels:
        print("benched: ok, the pull request carries %s" % LABEL)
        return 0
    for p in bad:
        print("benched: %s" % p)
    for line in instructions(bad):
        print(line)
    if not known:
        print("benched: WARN no pull request here, so its labels are unknown")
        return 0
    print("benched: FAIL %s (labels: %s) changes %d benched path%s without %s"
          % (head_ref, ", ".join(labels) or "none", len(bad), "" if len(bad) == 1 else "s", LABEL))
    return 1


if __name__ == "__main__":
    sys.exit(main())
