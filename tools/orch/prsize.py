#!/usr/bin/env python3
"""A branch's size under the pull request rule: production lines and lines in all (preflight's `size`).

    python3 tools/orch/prsize.py BASE HEAD [--warn 600] [--cap 1000] [--total-warn 2500]

Owner decision 2026-12-19 (D-SIZE-1219). Prints one `STATUS<TAB>message` line (PASS, WARN or FAIL)
and exits 0; tools/orch/preflight.sh reports it. FAIL over CAP production lines, WARN over WARN, and
WARN when the diff passes TOTAL_WARN lines not counting docs and pins (a heavy review); nothing else
refuses. The pre-push hook (outside this tree) enforces the same numbers with the same definition:

Production lines are lines added or deleted between BASE and HEAD in crates/*/src/**.rs and
crates/*/build.rs, outside an inline `#[cfg(test)]` module (lines at or below the attribute that
opens it, in the file before and after the change). Files under tests/, benches/, examples/, mutant/,
fixtures/ or testdata/, `*_test*.rs`, `tests.rs`, `test.rs`, `test_*.rs` and `@generated` files are
not production; nor are scenarios, docs, pins, baselines or tool scripts. It is the definition of
the 2026-12-18 pull request size audit, so the numbers compare with its evidence.
"""
import argparse
import re
import subprocess
import sys

CFG_TEST = re.compile(r"^\s*#\[cfg\(test\)\]")
MOD = re.compile(r"^\s*(pub(\(crate\))?\s+)?mod\s")
HUNK = re.compile(r"^@@ -(\d+)(?:,\d+)? \+(\d+)")
NOT_PROD_DIRS = ("tests", "benches", "examples", "mutant", "fixtures", "testdata")


def git(*args, cwd=None):
    return subprocess.run(["git", "-c", "core.quotepath=false", *args], cwd=cwd, capture_output=True,
                          text=True, check=True).stdout


def blob(rev, path, cwd=None):
    r = subprocess.run(["git", "cat-file", "blob", f"{rev}:{path}"], cwd=cwd, capture_output=True)
    return r.stdout.decode("utf-8", "replace") if r.returncode == 0 else None


def production(path):
    """True for a hand-written production Rust source path."""
    parts = path.split("/")
    if not path.endswith(".rs") or parts[0] != "crates" or len(parts) < 3:
        return False
    if len(parts) == 3:
        return parts[2] == "build.rs"
    if parts[2] != "src" or any(d in parts for d in NOT_PROD_DIRS):
        return False
    name = parts[-1]
    return not (name in ("tests.rs", "test.rs") or name.startswith("test_") or "_test" in name)


def docs_or_pins(path):
    """True for a path the total leaves out: docs, pins, lock files and baselines."""
    return (path.startswith("docs/") or path.endswith(".md") or "/baseline/" in path or "pins" in path.lower()
            or path.endswith(".lock"))


def generated(text):
    return text is not None and "@generated" in "\n".join(text.split("\n", 5)[:5])


def test_from(text):
    """1-based line of the first `#[cfg(test)]` followed within 2 lines by `mod`, else a huge number."""
    lines = (text or "").split("\n")
    for i, line in enumerate(lines):
        if CFG_TEST.match(line) and any(MOD.match(x) for x in lines[i + 1:i + 3]):
            return i + 1
    return 10**9


def measure(base, head, cwd=None):
    """(production lines, lines in all but docs and pins) for BASE..HEAD."""
    total, files = 0, []
    for line in git("diff", "--no-renames", "--numstat", base, head, cwd=cwd).splitlines():
        a, d, path = line.split("\t", 2)
        if a != "-" and not docs_or_pins(path):
            total += int(a) + int(d)
        if production(path):
            files.append(path)
    prod = 0
    if not files:
        return prod, total
    cur, skip, post_t, pre_t, old, new = None, False, 0, 0, 0, 0
    diff = git("diff", "--no-renames", "--no-ext-diff", "--no-color", "-U0", base, head, "--", *files, cwd=cwd)
    for line in diff.split("\n"):
        if line.startswith("diff --git"):
            cur = line.split(" b/", 1)[1]
            post, pre = blob(head, cur, cwd), blob(base, cur, cwd)
            skip = generated(post) or generated(pre)
            post_t, pre_t = test_from(post), test_from(pre)
        elif line.startswith("@@"):
            m = HUNK.match(line)
            old, new = int(m.group(1)), int(m.group(2))
        elif cur and line.startswith("+") and not line.startswith("+++"):
            prod += not skip and new < post_t
            new += 1
        elif cur and line.startswith("-") and not line.startswith("---"):
            prod += not skip and old < pre_t
            old += 1
    return prod, total


def verdict(prod, total, warn=600, cap=1000, total_warn=2500):
    """(STATUS, message) for the measured sizes."""
    msg = f"{prod} production .rs lines (warn over {warn}, refused over {cap}); {total} lines without docs and pins"
    if prod > cap:
        return "FAIL", msg + ": split it by concern into sequential pull requests (D-SIZE-1219)"
    notes = []
    if prod > warn:
        notes.append("over the warning: check it is one concern")
    if total > total_warn:
        notes.append(f"over {total_warn} lines in all: a heavy review, say why in the body")
    return ("WARN", msg + ": " + "; ".join(notes)) if notes else ("PASS", msg)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("base")
    ap.add_argument("head")
    ap.add_argument("--warn", type=int, default=600)
    ap.add_argument("--cap", type=int, default=1000)
    ap.add_argument("--total-warn", type=int, default=2500)
    a = ap.parse_args(argv)
    try:
        prod, total = measure(a.base, a.head)
    except subprocess.CalledProcessError as e:
        print(f"SKIP\tcannot measure: {(e.stderr or '').strip()[:120]}")
        return 0
    print("\t".join(verdict(prod, total, a.warn, a.cap, a.total_warn)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
