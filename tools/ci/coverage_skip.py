"""Decide whether the coverage job measures HEAD or skips it (issue #1575).

    python3 tools/ci/coverage_skip.py EVENT [LAST_COMMIT]   # prints `skip` or `measure`

A push skips when HEAD^1..HEAD holds only derived pins. The scheduled backstop (and a manual
dispatch) skips only when the code is already measured: LAST_COMMIT, the last row of
docs/hld/spec/coverage.json, exists and nothing but pins changed between it and HEAD. A pins-only
HEAD has the code tree of the commit under it, so measuring HEAD covers an unmeasured code commit.
Run it inside the repository, with enough history to reach LAST_COMMIT.
"""
import json
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pins  # noqa: E402

ROWS = "docs/hld/spec/coverage.json"


def _git(*args):
    return subprocess.run(["git", *args], capture_output=True, text=True)


def _pins_only(base):
    out = _git("diff", "--name-only", "--no-renames", base, "HEAD")
    return out.returncode == 0 and not pins.strays(out.stdout.splitlines())


def last_commit(path=ROWS):
    """The commit of the last measured row, or ''."""
    try:
        with open(path) as f:
            rows = json.load(f).get("rows") or []
    except (OSError, ValueError):
        return ""
    return rows[-1].get("commit", "") if rows else ""


def decide(event, last=""):
    if event == "push":
        return "skip" if _git("rev-parse", "--verify", "-q", "HEAD^1").returncode == 0 and _pins_only("HEAD^1") else "measure"
    if event in ("schedule", "workflow_dispatch"):
        if last and _git("cat-file", "-e", last + "^{commit}").returncode == 0 and _pins_only(last):
            return "skip"
    return "measure"


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    if not argv:
        raise SystemExit(__doc__)
    last = argv[1] if len(argv) > 1 else last_commit()
    print(decide(argv[0], last))
    return 0


if __name__ == "__main__":
    sys.exit(main())
