#!/usr/bin/env python3
"""Net-new logic line budget for a diff against a base commit (#3876).

    python3 tools/static/diffbudget.py [--base REF] [--head REF] [--root DIR] [--budget N] [--json]

Counts only added non-test, non-generated, non-doc lines after git's moved-code
detection (`--color-moved=zebra`, `-M -C`). Excludes deletions, moves, renames,
tests (`tests/`, `*_tests.rs`, `tests.rs`, `test_*.py`, `#[cfg(test)]` modules),
`scenarios/`, `docs/`, `*.md`, and generated pins (`tools/ci/pins.py`).
Prints the per-file table and total; always exits 0 (report step).
"""
import argparse
import json
import os
import re
import subprocess
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, os.path.join(ROOT, "tools", "ci"))
import diffbase  # noqa: E402
import pins  # noqa: E402

DEFAULT_BUDGET = 400
ANSI_RE = re.compile(r"\x1b\[[0-9;]*m")
HUNK_RE = re.compile(r"^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@")
RUST_TOK_RE = re.compile(
    r"//[^\n]*|/\*|[bc]?r(#*)\".*?\"\1|[bc]?\"(?:\\.|[^\"\\])*\""
    r"|b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^'\\\n])'"
    r"|'[a-zA-Z_][a-zA-Z0-9_]*"
    r"|0[xX][0-9a-fA-F_]+(?:[iu](?:8|16|32|64|128|size))?"
    r"|0[bB][01_]+(?:[iu](?:8|16|32|64|128|size))?"
    r"|0[oO][0-7_]+(?:[iu](?:8|16|32|64|128|size))?"
    r"|[0-9][0-9_]*(?:\.[0-9][0-9_]*)?(?:[eE][+-]?[0-9_]+)?(?:[iuf](?:8|16|32|64|128|size))?"
    r"|(?:r#)?[a-zA-Z_][a-zA-Z0-9_]*"
    r"|<<=|>>=|\.\.=|::|->|=>|\.\.|<<|>>|<=|>=|==|!=|&&|\|\||[+\-*/%&|^]="
    r"|[{}()\[\];,.:=<>+\-*/%&|^!?#@~$]",
    re.S,
)


def is_test_path(path):
    """True when `path` is a test source file (Rust or Python)."""
    parts = path.replace("\\", "/").lstrip("./").split("/")
    name = parts[-1]
    return (
        "tests" in parts[:-1]
        or name in ("tests.rs", "test.rs")
        or name.endswith(("_tests.rs", "_test.rs"))
        or (name.startswith("test_") and name.endswith(".py"))
    )


def is_excluded_path(path):
    """True when `path` is excluded from the net-new logic budget."""
    norm = path.replace("\\", "/").lstrip("./")
    if not norm:
        return True
    parts = norm.split("/")
    return parts[0] in ("docs", "scenarios") or parts[-1].endswith(".md") or is_test_path(norm) or pins.ours(norm)


def resolve_base(base, head="HEAD", root=ROOT):
    """Resolve the merge-base commit to diff from, honouring PR merge-commit parents."""
    since, note = diffbase.diff_base(base, cwd=root) if head == "HEAD" else (base, "")
    mb = subprocess.run(["git", "merge-base", since, head], cwd=root, capture_output=True, text=True)
    return (mb.stdout.strip(), note) if (mb.returncode == 0 and mb.stdout.strip()) else (since, note)


def lex_rust(src):
    """Yield (token_text, 1-based line) for Rust source with comments stripped."""
    n, skip_until, line, last = len(src), 0, 1, 0
    for m in RUST_TOK_RE.finditer(src):
        st = m.start()
        if st < skip_until:
            continue
        s = m.group(0)
        if s[0] == "/" and len(s) > 1:
            if s[1] == "/":
                continue
            if s[1] == "*":
                depth, i = 1, m.end()
                while i < n and depth > 0:
                    j1, j2 = src.find("/*", i), src.find("*/", i)
                    if j2 < 0:
                        i = n
                        break
                    if 0 <= j1 < j2:
                        depth, i = depth + 1, j1 + 2
                    else:
                        depth, i = depth - 1, j2 + 2
                skip_until = i
                continue
        line += src.count("\n", last, st)
        last = st
        yield s, line


def _skip_group(toks, i, open_c, close_c):
    """Return index just after the matching `close_c` for `open_c` at `i - 1`."""
    depth, n = 1, len(toks)
    while i < n and depth > 0:
        if toks[i][0] == open_c:
            depth += 1
        elif toks[i][0] == close_c:
            depth -= 1
        i += 1
    return i


def cfg_test_lines(src):
    """Return the set of 1-based line numbers inside #[cfg(test)] items."""
    if "cfg" not in src or "test" not in src:
        return set()
    toks = list(lex_rust(src))
    out, i, n = set(), 0, len(toks)
    while i < n:
        if toks[i][0] == "#" and i + 1 < n and toks[i + 1][0] == "[":
            start_line = toks[i][1]
            j = _skip_group(toks, i + 2, "[", "]")
            inner = [t for t, _ in toks[i + 2 : j - 1]]
            is_cfg_test = (
                len(inner) >= 4
                and inner[0] == "cfg"
                and inner[1] == "("
                and (inner[2] == "test" or (len(inner) >= 6 and inner[2] == "all" and inner[3] == "(" and "test" in inner[4:]))
            )
            if not is_cfg_test:
                i = j
                continue
            while j + 1 < n and toks[j][0] == "#" and toks[j + 1][0] == "[":
                j = _skip_group(toks, j + 2, "[", "]")
            while j < n and toks[j][0] not in ("{", ";"):
                j += 1
            if j >= n:
                break
            if toks[j][0] == ";":
                end_line, j = toks[j][1], j + 1
            else:
                j = _skip_group(toks, j + 1, "{", "}")
                end_line = toks[j - 1][1]
            out.update(range(start_line, end_line + 1))
            i = j
            continue
        i += 1
    return out


def diff_changes(root, base_sha, head="HEAD", pathspec=None):
    """Return (added_by_file, moved_count, deleted_by_file) from git diff with move detection."""
    cmd = [
        "git", "-c", "core.quotepath=false",
        "-c", "color.diff.new=green", "-c", "color.diff.old=red",
        "-c", "color.diff.newMoved=magenta", "-c", "color.diff.newMovedAlternative=magenta",
        "-c", "color.diff.newMovedDimmed=magenta", "-c", "color.diff.newMovedAlternativeDimmed=magenta",
        "-c", "color.diff.frag=cyan", "-c", "color.diff.meta=bold",
        "diff", "--no-ext-diff", "--no-textconv", "--color=always",
        "--color-moved=zebra", "--color-moved-ws=allow-indentation-change",
        "-M", "-C", "-U0", base_sha, head,
    ]
    if pathspec:
        cmd.extend(["--", *pathspec])
    proc = subprocess.run(cmd, cwd=root, capture_output=True, text=True)
    if proc.returncode != 0:
        raise RuntimeError(f"git diff failed: {proc.stderr.strip()}")
    added, deleted, moved = {}, {}, 0
    old_path = new_path = None
    old_ln = new_ln = 0
    for raw in proc.stdout.splitlines():
        plain = ANSI_RE.sub("", raw)
        if plain.startswith("diff --git "):
            old_path = new_path = None
        elif plain.startswith("--- "):
            old_path = plain[6:] if plain.startswith("--- a/") else None
        elif plain.startswith("+++ "):
            new_path = plain[6:] if plain.startswith("+++ b/") else None
        elif plain.startswith("@@ "):
            m = HUNK_RE.match(plain)
            if m:
                old_ln, new_ln = int(m.group(1)), int(m.group(2))
        elif plain.startswith("+") and not plain.startswith("+++"):
            if new_path is not None:
                if raw.startswith("\x1b[35m"):
                    moved += 1
                else:
                    added.setdefault(new_path, set()).add(new_ln)
            new_ln += 1
        elif plain.startswith("-") and not plain.startswith("---"):
            if old_path is not None:
                deleted.setdefault(old_path, set()).add(old_ln)
            old_ln += 1
    return added, moved, deleted


def git_blob(root, rev, path):
    proc = subprocess.run(["git", "cat-file", "-p", f"{rev}:{path}"], cwd=root, capture_output=True)
    return proc.stdout.decode("utf-8", "replace") if proc.returncode == 0 else None


def measure(root, base, head="HEAD"):
    """Compute per-file net-new logic line counts and total moved lines excluded."""
    base_sha, note = resolve_base(base, head, root)
    added, moved, _ = diff_changes(root, base_sha, head)
    counts = {}
    for path, lines in added.items():
        if is_excluded_path(path):
            continue
        kept = lines
        if path.endswith(".rs"):
            src = git_blob(root, head, path)
            if src:
                kept = lines - cfg_test_lines(src)
        if kept:
            counts[path] = len(kept)
    rows = sorted(counts.items(), key=lambda kv: (-kv[1], kv[0]))
    return {"total": sum(counts.values()), "moved": moved, "rows": rows, "note": note}


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--base", default="origin/main", help="base commit/ref to diff against")
    ap.add_argument("--head", default="HEAD", help="head commit/ref (default HEAD)")
    ap.add_argument("--root", default=ROOT, help="repository root")
    ap.add_argument("--budget", type=int, default=DEFAULT_BUDGET, help="net-new line budget")
    ap.add_argument("--json", action="store_true", help="emit JSON report")
    a = ap.parse_args(argv)
    if not a.base:
        print("diffbudget: skipped (no base)")
        return 0
    res = measure(a.root, a.base, a.head)
    if a.json:
        print(json.dumps({
            "total": res["total"], "budget": a.budget, "over": res["total"] > a.budget,
            "moved": res["moved"], "files": [{"path": p, "lines": n} for p, n in res["rows"]],
        }, indent=2))
        return 0
    if res["note"]:
        print(res["note"])
    for path, n in res["rows"]:
        print(f"{n:6d}  {path}")
    status = "OVER budget" if res["total"] > a.budget else "within budget"
    print(f"diffbudget: {res['total']} net-new logic lines (budget {a.budget}, {status}; {res['moved']} moved excluded, {len(res['rows'])} files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
