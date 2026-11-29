#!/usr/bin/env python3
"""Checks the repo's Python tools with the standard library only.

    python3 tools/static/pycheck.py [FILE_OR_DIR...]    # default: tools/

For every .py file: it compiles (py_compile), it imports nothing it never uses,
and it reads no name that is bound nowhere in the file and is not a builtin.
The name check ignores scopes (a name bound anywhere in the file counts as
bound), so it misses some errors but never flags correct code. tools/static/
fixtures/ is skipped unless named. A tools/gate.sh step (`python`).

Tiers: a file that does not compile, or reads an undefined name, fails (hard).
An unused import fails unless tools/static/baseline/python-unused.txt lists it
as `FILE NAME` (ratchet); a listed entry the code no longer has prints a
"stale, remove me" line and does not fail.
"""

import ast
import builtins
import py_compile
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FIXTURES = ROOT / "tools" / "static" / "fixtures"
BASELINE = ROOT / "tools" / "static" / "baseline" / "python-unused.txt"
IMPLICIT = {"__file__", "__name__", "__doc__", "__spec__", "__builtins__", "__package__"}


def bound_names(tree):
    """Every name the file binds anywhere, in any scope."""
    out = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Name) and isinstance(node.ctx, (ast.Store, ast.Del)):
            out.add(node.id)
        elif isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            out.add(node.name)
        elif isinstance(node, ast.arg):
            out.add(node.arg)
        elif isinstance(node, (ast.Import, ast.ImportFrom)):
            for a in node.names:
                out.add((a.asname or a.name).split(".")[0])
        elif isinstance(node, ast.ExceptHandler) and node.name:
            out.add(node.name)
        elif isinstance(node, (ast.Global, ast.Nonlocal)):
            out.update(node.names)
        elif isinstance(node, (ast.MatchAs, ast.MatchStar)) and node.name:
            out.add(node.name)
        elif isinstance(node, ast.MatchMapping) and node.rest:
            out.add(node.rest)
        elif isinstance(node, getattr(ast, "TypeVar", ())):
            out.add(node.name)
    return out


def exported(tree):
    """Names listed in a module-level __all__."""
    for node in tree.body:
        if isinstance(node, ast.Assign) and any(isinstance(t, ast.Name) and t.id == "__all__" for t in node.targets):
            if isinstance(node.value, (ast.List, ast.Tuple)):
                return {e.value for e in node.value.elts if isinstance(e, ast.Constant)}
    return set()


def check_file(path):
    problems = []
    try:
        py_compile.compile(str(path), doraise=True, cfile=None, optimize=-1)
    except py_compile.PyCompileError as e:
        return [(None, f"{path}: does not compile: {e.msg.strip().splitlines()[-1]}")]
    tree = ast.parse(path.read_text(encoding="utf-8"), filename=str(path))
    loads = {n.id for n in ast.walk(tree) if isinstance(n, ast.Name) and isinstance(n.ctx, ast.Load)}
    # Names inside string annotations count as used.
    for n in ast.walk(tree):
        if isinstance(n, ast.Constant) and isinstance(n.value, str) and n.value.isidentifier():
            loads.add(n.value)
    used = loads | exported(tree)
    for node in ast.walk(tree):
        if isinstance(node, (ast.Import, ast.ImportFrom)):
            if isinstance(node, ast.ImportFrom) and node.module == "__future__":
                continue
            for a in node.names:
                name = (a.asname or a.name).split(".")[0]
                if a.name != "*" and name not in used:
                    problems.append((f"{rel(path)} {name}", f"{path}:{node.lineno}: '{name}' imported but unused"))
    known = bound_names(tree) | set(dir(builtins)) | IMPLICIT
    for node in ast.walk(tree):
        if isinstance(node, ast.Name) and isinstance(node.ctx, ast.Load) and node.id not in known:
            problems.append((None, f"{path}:{node.lineno}: undefined name '{node.id}'"))
    return problems


def rel(path):
    try:
        return str(path.resolve().relative_to(ROOT))
    except ValueError:
        return str(path)


def baseline():
    if not BASELINE.exists():
        return set()
    lines = BASELINE.read_text(encoding="utf-8").splitlines()
    return {l.strip() for l in lines if l.strip() and not l.startswith("#")}


def files(args):
    if not args:
        return sorted(p for p in (ROOT / "tools").rglob("*.py") if FIXTURES not in p.parents)
    out = []
    for a in map(Path, args):
        out.extend(sorted(a.rglob("*.py")) if a.is_dir() else [a])
    return out


def main(argv):
    paths = files(argv[1:])
    allowed = baseline() if not argv[1:] else set()
    found = [p for f in paths for p in check_file(f)]
    failing = [msg for key, msg in found if key not in allowed]
    for msg in failing:
        print(msg)
    keys = {key for key, _ in found}
    for key in sorted(allowed - keys):
        print(f"python: stale, remove me from {rel(BASELINE)}: {key}")
    held = len(allowed & keys)
    print(f"python: {len(paths)} files, {len(failing)} new problems [hard: compile, undefined names; ratchet: unused imports, {held} in baseline]")
    return 1 if failing else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
