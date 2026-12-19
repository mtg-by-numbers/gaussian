#!/usr/bin/env python3
"""The static ratchet: today's violations are listed; new ones fail.

    python3 tools/static/ratchet.py            # check against tools/static/baseline/ratchet.txt
    python3 tools/static/ratchet.py --update   # rewrite the baseline (only to remove entries)

A tools/gate.sh step (`ratchet`). It counts, per item, what these find:

  complexity     clippy cognitive_complexity, too_many_lines, too_many_arguments
                 (thresholds in clippy.toml), every crate's lib and bin targets
  fn-length      non-test prod fn body > 80 code lines (tools/static/fn_limits.py)
  fn-nesting     non-test prod fn control-flow nesting depth > 4 (fn_limits.py)
  fn-complexity  non-test prod fn cognitive complexity > 25 (fn_limits.py)
  panic          clippy indexing_slicing, unwrap_used, expect_used, panic, unreachable,
                 todo, unimplemented: the core crates' lib targets only, never tests
  allow          an `allow`/`expect` attribute naming one of those lints, in any
                 crate's src/ (it would hide the item from the ratchet)
  file-length    warning only: a .rs file under crates/ longer than FILE_CAP (750) lines
  literal        a full literal of a shared struct (`Body`) with no `..base`
                 (tools/static/struct_literals.py); keyed by item and ordinal
  machete        a dependency cargo-machete finds unused

Each violation is keyed `check crate file item` (item: the enclosing `impl`, `mod`
and `fn` path, never a line number, so edits elsewhere do not churn it). A key
not in the baseline fails. A baseline key the code no longer has prints a
"stale, remove me" line and does not fail, so concurrent PRs never fight over
the file: they only ever delete lines from it. Design: docs/hld/14-speed-alloc.md,
"Invariants and verify".
"""

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import diffbudget  # noqa: E402
import fn_limits  # noqa: E402
import struct_literals  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
BASELINE = ROOT / "tools" / "static" / "baseline" / "ratchet.txt"
CORE = ("gx-state", "gx-prog", "gx-view", "gx-core")
# Warning-only file-size threshold (#3876; owner decision 2026-12-19, D-SIZE-1219: length
# alone refuses nothing, hotspots.py names the files to split); function-level limits in
# fn_limits.py replace the old hard file cap.
FILE_CAP = 750
COMPLEXITY = ("cognitive_complexity", "too_many_lines", "too_many_arguments")
PANIC = ("indexing_slicing", "unwrap_used", "expect_used", "panic", "unreachable", "todo", "unimplemented")

ITEM_RE = re.compile(r"\b(fn|mod|trait|impl|const|static)\b")
CLOSE = {"(": ")", "[": "]", "{": "}"}


def skip_group(code, i):
    """The index just past the bracket group opening at i."""
    stack, j = [CLOSE[code[i]]], i + 1
    while j < len(code) and stack:
        if code[j] in CLOSE:
            stack.append(CLOSE[code[j]])
        elif code[j] == stack[-1]:
            stack.pop()
        j += 1
    return j


def head_stop(code, i):
    """The first `{` or `;` at or after i outside (), []."""
    while i < len(code) and code[i] not in "{;":
        i = skip_group(code, i) if code[i] in "([" else i + 1
    return i


def strip(text):
    """The source with comments, strings and char literals blanked; lines kept."""
    out, i, n = [], 0, len(text)
    while i < n:
        c = text[i]
        if text.startswith("//", i):
            j = text.find("\n", i)
            j = n if j < 0 else j
            out.append(" " * (j - i))
            i = j
        elif text.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if text.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif text.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            out.append(re.sub(r"[^\n]", " ", text[i:j]))
            i = j
        elif (m := re.compile(r'b?r(#*)"').match(text, i)) and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            end = text.find('"' + m.group(1), m.end())
            j = n if end < 0 else end + 1 + len(m.group(1))
            out.append(re.sub(r"[^\n]", " ", text[i:j]))
            i = j
        elif c == '"':
            j = i + 1
            while j < n and text[j] != '"':
                j += 2 if text[j] == "\\" else 1
            out.append(re.sub(r"[^\n]", " ", text[i : j + 1]))
            i = j + 1
        elif c == "'" and (m := re.compile(r"'(\\.[^']*|[^\\'])'").match(text, i)):
            out.append(" " * len(m.group(0)))
            i = m.end()
        else:
            out.append(c)
            i += 1
    return "".join(out)


def items(path):
    """(start_line, end_line, name) for every fn, mod, trait and impl block and const or static item."""
    try:
        code = strip(path.read_text(encoding="utf-8"))
    except OSError:
        return []
    line_at = [0]
    for ch in code:
        line_at.append(line_at[-1] + (ch == "\n"))
    found = []
    for m in ITEM_RE.finditer(code):
        head_end = head_stop(code, m.end())
        if m.group(1) in ("const", "static"):
            if code[: m.start()].rstrip()[-1:] in ("<", ","):
                continue  # a const generic parameter, not an item
            word = re.match(r"\s+(?:mut\s+)?([A-Z_][A-Z0-9_]*)\s*:", code[m.end() :])
            if not word:
                continue
            j = m.end()
            while j < len(code) and code[j] != ";":
                j = skip_group(code, j) if code[j] in "([{" else j + 1
            found.append((line_at[m.start()] + 1, line_at[min(j, len(code) - 1)] + 1, word.group(1)))
            continue
        if head_end >= len(code) or code[head_end] != "{":
            continue
        head = " ".join(code[m.end() : head_end].split())
        if m.group(1) == "impl":
            head = re.sub(r"^<[^{]*?>\s*", "", head)
            head = re.sub(r"\s+where\b.*$", "", head)
            parts = head.split(" for ")
            ty = re.sub(r"<.*", "", parts[-1]).split("::")[-1].strip()
            name = f"<{ty} as {re.sub(r'<.*', '', parts[0]).split('::')[-1].strip()}>" if len(parts) > 1 else ty
        else:
            word = re.match(r"\s*([A-Za-z_][A-Za-z0-9_]*)", head)
            if not word:
                continue
            name = word.group(1)
        depth, j = 0, head_end
        while j < len(code):
            if code[j] == "{":
                depth += 1
            elif code[j] == "}":
                depth -= 1
                if depth == 0:
                    break
            j += 1
        found.append((line_at[m.start()] + 1, line_at[min(j, len(code) - 1)] + 1, name))
    return found


_ITEMS = {}


def item_at(path, line):
    if path not in _ITEMS:
        _ITEMS[path] = items(path)
    chain = sorted((s, e, n) for s, e, n in _ITEMS[path] if s <= line <= e)
    return "::".join(n for _, _, n in chain) or "<top>"


def rel(path, root):
    p = Path(path)
    if not p.is_absolute():
        p = (root / p).resolve()
    s = str(p)
    if "/out/" in s:
        return "<out>/" + s.split("/out/", 1)[1], p
    try:
        return str(p.relative_to(root)), p
    except ValueError:
        return s, p


def package_name(pid):
    """`path+file:///…/gx-state#0.0.0` or `registry+…#name@1.0` to the package name."""
    where, _, tail = pid.partition("#")
    return tail.split("@")[0] if "@" in tail else where.rstrip("/").rsplit("/", 1)[-1]


def clippy(args, root):
    lints = [f"clippy::{n}" for n in COMPLEXITY + PANIC]
    cmd = ["cargo", "clippy", "--quiet", "--message-format=json", "--lib", "--bins", "--target-dir", str(args.target_dir)]
    cmd += ["--manifest-path", str(args.manifest_path)] if args.manifest_path else ["--workspace"]
    cmd += ["--"] + [f"-W{lint}" for lint in lints]
    proc = subprocess.run(cmd, cwd=root, capture_output=True, text=True)
    keys, built = set(), False
    for raw in proc.stdout.splitlines():
        msg = json.loads(raw)
        if msg.get("reason") == "build-finished":
            built = msg.get("success", False)
        if msg.get("reason") != "compiler-message" or not set(msg["target"]["kind"]) & {"lib", "rlib", "bin"}:
            continue
        code = (msg["message"].get("code") or {}).get("code") or ""
        lint = code.removeprefix("clippy::")
        crate = package_name(msg["package_id"])
        if lint in PANIC and crate not in args.core:
            continue
        if lint not in COMPLEXITY + PANIC:
            continue
        span = next(s for s in msg["message"]["spans"] if s["is_primary"])
        name, path = rel(span["file_name"], root)
        check = "complexity" if lint in COMPLEXITY else "panic"
        keys.add(f"{check}:{lint}\t{crate}\t{name}\t{item_at(path, span['line_start'])}")
    if not built:
        sys.stderr.write(proc.stderr[-4000:])
        raise SystemExit("ratchet: clippy failed to build")
    return keys


def crate_of(path, root):
    parts = path.relative_to(root).parts
    return parts[1] if len(parts) > 1 and parts[0] == "crates" else root.name


def sources(root):
    for p in sorted(root.rglob("*.rs")):
        r = p.relative_to(root).parts
        if "target" in r or "lint" in r or r[0] in ("tools", ".bin") or r[0].startswith("."):
            continue
        yield p


def text_checks(root):
    keys, warnings, details = set(), [], {}
    allow = re.compile(r"#!?\[\s*(?:allow|expect)\s*\(([^\]]*)\)")
    for p in sources(root):
        text = p.read_text(encoding="utf-8")
        rel_path = p.relative_to(root)
        name, crate = str(rel_path), crate_of(p, root)
        lines = text.count("\n") + (not text.endswith("\n") and bool(text))
        if lines > FILE_CAP:
            warnings.append(f"file-length\t{crate}\t{name}\t({lines} > {FILE_CAP} lines)")
        stripped, seen = strip(text), {}
        for line, ty in struct_literals.literals(stripped):
            item = item_at(p, line)
            seen[item, ty] = seen.get((item, ty), 0) + 1
            keys.add(f"literal:{ty}\t{crate}\t{name}\t{item}#{seen[item, ty]}")
        parts = rel_path.parts
        if ("src" in parts or "bin" in parts) and not diffbudget.is_test_path(name):
            for check, _, line, val, lim in fn_limits.violations(text):
                k = f"{check}\t{crate}\t{name}\t{item_at(p, line)}"
                keys.add(k)
                details[k] = f"({val} > {lim})"
        if "src" not in parts:
            continue
        for m in allow.finditer(text):
            for lint in re.findall(r"clippy::(\w+)", m.group(1)):
                if lint in COMPLEXITY + PANIC:
                    line = text.count("\n", 0, m.start()) + 1
                    keys.add(f"allow:{lint}\t{crate}\t{name}\t{item_at(p, line + 1)}")
    return keys, warnings, details


def machete(args, root):
    # Only crates/ in the workspace: tools/static/fixtures/ holds unused deps on purpose.
    where = "crates" if (root / "crates").is_dir() else "."
    proc = subprocess.run(["cargo", "machete", where], cwd=root, capture_output=True, text=True)
    keys, crate, manifest = set(), None, None
    for line in proc.stdout.splitlines():
        if m := re.match(r"^(\S+) -- (\S+):$", line):
            crate, manifest = m.group(1), str((root / m.group(2)).resolve().relative_to(root))
        elif line.startswith("\t") and crate:
            keys.add(f"machete\t{crate}\t{manifest}\t{line.strip()}")
    if proc.returncode not in (0, 1):
        sys.stderr.write(proc.stderr[-2000:])
        raise SystemExit("ratchet: cargo machete failed")
    return keys


def load(path):
    if not path.exists():
        return set()
    return {l for l in path.read_text(encoding="utf-8").splitlines() if l.strip() and not l.startswith("#")}


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", type=Path, default=ROOT, help="tree to check (a fixture's root)")
    ap.add_argument("--manifest-path", type=Path, help="check this crate instead of the workspace")
    ap.add_argument("--core", nargs="*", default=list(CORE), help="crates the panic lints cover")
    ap.add_argument("--baseline", type=Path, default=BASELINE)
    ap.add_argument("--target-dir", type=Path, default=ROOT / "target" / "static")
    ap.add_argument("--text-only", action="store_true", help="run text checks only (skip clippy and machete)")
    ap.add_argument("--update", action="store_true")
    args = ap.parse_args(argv)
    _ITEMS.clear()
    root = args.root.resolve()
    text_keys, warnings, details = text_checks(root)
    found = text_keys if args.text_only else (clippy(args, root) | text_keys | machete(args, root))
    held = load(args.baseline)
    if args.update:
        header = "# The static ratchet's baseline (tools/static/ratchet.py): check, crate, file, item.\n"
        header += "# Remove a line when its violation goes; never add one (fix the code instead).\n"
        args.baseline.write_text(header + "".join(k + "\n" for k in sorted(found)), encoding="utf-8")
        print(f"ratchet: wrote {len(found)} entries to {args.baseline}")
        return 0
    for w in sorted(warnings):
        print("ratchet: WARN " + w.replace("\t", "  "))
    new = sorted(found - held)
    for k in new:
        tail = f"  {details[k]}" if k in details else ""
        print("ratchet: NEW " + k.replace("\t", "  ") + tail)
    for k in sorted(held - found):
        print("ratchet: stale, remove me: " + k.replace("\t", "  "))
    by = {}
    for k in found & held:
        by[k.split("\t")[0].split(":")[0]] = by.get(k.split("\t")[0].split(":")[0], 0) + 1
    summary = ", ".join(f"{c} {n}" for c, n in sorted(by.items())) or "none"
    warn_note = f", {len(warnings)} warning(s)" if warnings else ""
    print(f"ratchet: {len(new)} new, {len(held - found)} stale{warn_note}, held in baseline: {summary} [tier: ratchet]")
    if new:
        print(f"ratchet: fix the code; {args.baseline.relative_to(ROOT) if args.baseline.is_relative_to(ROOT) else args.baseline} only shrinks")
    return 1 if new else 0


if __name__ == "__main__":
    sys.exit(main())
