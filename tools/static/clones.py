#!/usr/bin/env python3
"""Token-level clone gate over added Rust code in a diff (#3876).

    python3 tools/static/clones.py [--base REF] [--head REF] [--root DIR] [--min-tokens N]

Tokenizes Rust source (strips comments and whitespace, normalizes identifiers
and literals, skips `use ...;` imports and `#[cfg(test)]` modules), hashes
50-token rolling windows of added non-test Rust code, and matches them against
existing `crates/**/*.rs` at the base commit. Skips `const`/`static` items, windows under 40% structural
tokens (literal tables) and paths in tools/static/clones-ignore.txt. Exits 1 on any new clone of 50+
tokens, printing the added file:line and the original file:line to extend.
"""
import argparse
import fnmatch
import os
import subprocess
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import diffbudget  # noqa: E402

ROOT = diffbudget.ROOT
DEFAULT_MIN_TOKENS = 50
MIN_STRUCTURAL = 0.4  # a window needs this share of tokens that are not literals or commas
IGNORE_FILE = "tools/static/clones-ignore.txt"
SKIP = 0  # token id of a masked token (const/static initializer); no window containing one counts
_IGNORE = []
HASH_BASE, HASH_MOD = 131, (1 << 61) - 1
KEYWORDS = frozenset(
    "as async await break const continue crate dyn else enum extern false fn for if impl in "
    "let loop match mod move mut pub ref return self Self static struct super trait true type "
    "unsafe use where while yield".split()
)
_TOK_IDS = {}


def _tid(tok):
    v = _TOK_IDS.get(tok)
    if v is None:
        v = _TOK_IDS[tok] = len(_TOK_IDS) + 1
    return v


def _normalize(s):
    c0 = s[0]
    if c0 == '"' or c0.isdigit():
        return "LIT"
    if c0 == "'":
        return "LIT" if len(s) > 1 and s[-1] == "'" else "LT"
    if c0.isalpha() or c0 == "_":
        if s[-1] in "\"'" or (c0 in "bcr" and '"' in s):
            return "LIT"
        return s if s in KEYWORDS else "ID"
    return s


def _drop_vis_prefix(toks, lines):
    pub_id = _tid("pub")
    if toks and toks[-1] == pub_id:
        toks.pop()
        lines.pop()
    elif toks and toks[-1] == _tid(")"):
        lparen, rparen, depth, idx = _tid("("), _tid(")"), 1, len(toks) - 2
        while idx >= 0 and depth > 0:
            depth += 1 if toks[idx] == rparen else (-1 if toks[idx] == lparen else 0)
            idx -= 1
        if depth == 0 and idx >= 0 and toks[idx] == pub_id:
            del toks[idx:]
            del lines[idx:]


def _mask_consts(toks):
    """Replace `const`/`static` item tokens, up to the closing `;`, with SKIP (data tables)."""
    ids = {k: _tid(k) for k in ("const", "static", "fn", "unsafe", "async", "extern", "<", ",", "*", ";", "(", "[", "{", ")", "]", "}")}
    opens, closes = {ids["("], ids["["], ids["{"]}, {ids[")"], ids["]"], ids["}"]}
    i, n = 0, len(toks)
    while i < n:
        t = toks[i]
        prev = toks[i - 1] if i else 0
        nxt = toks[i + 1] if i + 1 < n else 0
        item = t in (ids["const"], ids["static"]) and prev not in (ids["<"], ids[","], ids["*"])
        if not item or nxt in (ids["fn"], ids["unsafe"], ids["async"], ids["extern"]):
            i += 1
            continue
        depth = 0
        while i < n:
            u = toks[i]
            depth += 1 if u in opens else (-1 if u in closes else 0)
            toks[i] = SKIP
            i += 1
            if u == ids[";"] and depth <= 0:
                break
    return toks


def ignored(path):
    return any(fnmatch.fnmatch(path, g) for g in _IGNORE)


def load_ignore(root):
    """Path globs from tools/static/clones-ignore.txt (one per line, `#` comments)."""
    try:
        with open(os.path.join(root, IGNORE_FILE), encoding="utf-8") as f:
            lines = [ln.split("#", 1)[0].strip() for ln in f]
    except OSError:
        lines = []
    _IGNORE[:] = [ln for ln in lines if ln]


def structural_ok(win):
    """True when the window has no masked token and enough keywords, operators and braces."""
    if SKIP in win:
        return False
    skip = {_tid("LIT"), _tid(",")}
    return sum(1 for t in win if t not in skip) >= MIN_STRUCTURAL * len(win)


def tokenize_prod(src):
    """Return (tok_ids, line_nos) for non-test, non-import Rust code."""
    skip_lines = diffbudget.cfg_test_lines(src)
    toks, lines, in_use, use_ln = [], [], 0, 0
    for s, ln in diffbudget.lex_rust(src):
        if ln in skip_lines:
            continue
        if in_use == 1:
            if s == "<":  # Rust 2024 precise capturing `use<...>`
                in_use = 0
                toks.append(_tid("use"))
                lines.append(use_ln)
            else:
                _drop_vis_prefix(toks, lines)
                in_use = 0 if s == ";" else 2
                continue
        elif in_use == 2:
            if s == ";":
                in_use = 0
            continue
        if s == "use":
            in_use, use_ln = 1, ln
            continue
        toks.append(_tid(_normalize(s)))
        lines.append(ln)
    return _mask_consts(toks), lines


def _is_prod_rs(path):
    return (
        path.startswith("crates/") and path.endswith(".rs") and not diffbudget.is_test_path(path) and not ignored(path)
    )


def _window_hashes(toks, w):
    n = len(toks)
    if n < w:
        return
    h = 0
    for i in range(w):
        h = (h * HASH_BASE + toks[i]) % HASH_MOD
    yield 0, h
    power = pow(HASH_BASE, w - 1, HASH_MOD)
    for i in range(w, n):
        h = ((h - toks[i - w] * power) * HASH_BASE + toks[i]) % HASH_MOD
        yield i - w + 1, h


def _added_runs(root, head, added_by_file, w):
    runs, need = [], {}
    for path in sorted(p for p in added_by_file if _is_prod_rs(p)):
        src = diffbudget.git_blob(root, head, path)
        if not src:
            continue
        lset = added_by_file[path]
        run_t, run_l = [], []

        def flush():
            if len(run_t) >= w:
                rid = len(runs)
                runs.append((path, list(run_t), list(run_l)))
                for off, h in _window_hashes(run_t, w):
                    if not structural_ok(run_t[off : off + w]):
                        continue
                    need.setdefault(h, []).append((rid, off, tuple(run_t[off : off + w])))

        for t, ln in zip(*tokenize_prod(src)):
            if ln in lset:
                run_t.append(t)
                run_l.append(ln)
            elif run_t:
                flush()
                run_t, run_l = [], []
        if run_t:
            flush()
    return runs, need


def _base_rs_blobs(root, base_sha):
    ls = subprocess.run(["git", "ls-tree", "-r", base_sha, "--", "crates"], cwd=root, capture_output=True, text=True)
    if ls.returncode != 0:
        return
    entries = [(m.split()[2], p) for ln in ls.stdout.splitlines() for m, p in [ln.split("\t", 1)] if _is_prod_rs(p)]
    if not entries:
        return
    raw = subprocess.run(
        ["git", "cat-file", "--batch"], cwd=root, input="".join(o + "\n" for o, _ in entries).encode(),
        capture_output=True, check=True,
    ).stdout
    off = 0
    for _, path in entries:
        nl = raw.index(b"\n", off)
        size = int(raw[off:nl].split()[2])
        yield path, raw[nl + 1 : nl + 1 + size].decode("utf-8", "replace")
        off = nl + 1 + size + 1


def find_clones(root, base, head="HEAD", min_tokens=DEFAULT_MIN_TOKENS):
    """Return (findings, run_count, base_files_scanned, note)."""
    load_ignore(root)
    base_sha, note = diffbudget.resolve_base(base, head, root)
    added, _, deleted = diffbudget.diff_changes(root, base_sha, head, pathspec=["crates"])
    runs, need = _added_runs(root, head, added, min_tokens)
    if not need:
        return [], 0, 0, note
    hits, scanned = {}, 0
    for base_path, body in _base_rs_blobs(root, base_sha):
        scanned += 1
        toks, lines = tokenize_prod(body)
        if len(toks) < min_tokens:
            continue
        del_set = deleted.get(base_path)
        for idx, h in _window_hashes(toks, min_tokens):
            cands = need.get(h)
            if not cands or (del_set and all(ln in del_set for ln in lines[idx : idx + min_tokens])):
                continue
            win, orig = tuple(toks[idx : idx + min_tokens]), (base_path, lines[idx])
            for rid, off, awin in cands:
                if win == awin and ((rid, off) not in hits or orig < hits[(rid, off)]):
                    hits[(rid, off)] = orig
    by_run, findings = {}, []
    for (rid, off), orig in hits.items():
        by_run.setdefault(rid, []).append((off, orig))
    for rid, items in sorted(by_run.items()):
        items.sort()
        apath, _, alines = runs[rid]
        st, end, orig = items[0][0], items[0][0] + min_tokens, items[0][1]
        for off, o in items[1:]:
            if off <= end:
                end = max(end, off + min_tokens)
            else:
                findings.append((apath, alines[st], end - st, orig[0], orig[1]))
                st, end, orig = off, off + min_tokens, o
        findings.append((apath, alines[st], end - st, orig[0], orig[1]))
    return findings, len(runs), scanned, note


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--base", default="origin/main", help="base commit/ref to compare against")
    ap.add_argument("--head", default="HEAD", help="head commit/ref (default HEAD)")
    ap.add_argument("--root", default=ROOT, help="repository root")
    ap.add_argument("--min-tokens", type=int, default=DEFAULT_MIN_TOKENS, help="minimum clone window in tokens")
    ap.add_argument("--report", action="store_true", help="report tier: print the findings and exit 0")
    a = ap.parse_args(argv)
    if not a.base:
        print("clones: skipped (no base)")
        return 0
    findings, runs, scanned, note = find_clones(a.root, a.base, a.head, a.min_tokens)
    if note:
        print(note)
    for apath, aline, length, opath, oline in findings:
        print(f"clones: {apath}:{aline} ({length} tokens) duplicates {opath}:{oline} — extend the original instead")
    if findings and a.report:
        print(f"clones: REPORT {len(findings)} new clone(s) of >= {a.min_tokens} tokens found (report tier, not failing)")
        return 0
    if findings:
        print(f"clones: FAIL {len(findings)} new clone(s) of >= {a.min_tokens} tokens found")
        return 1
    print(f"clones: ok ({runs} added Rust span(s) >= {a.min_tokens} tokens checked against {scanned} base files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
