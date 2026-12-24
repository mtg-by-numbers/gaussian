#!/usr/bin/env python3
"""Refuse a test source, or a data file it reads, that its Bazel target cannot see.

    python3 tools/static/bazel_test_data.py [--root DIR]

`gx_tests` (tools/build/tests.bzl) links each `tests/*.rs` into a bundled `rust_test` and
builds its `srcs` from three things only:

    [src] + glob(["tests/<name>/**/*.rs"]) + extra_srcs.get(name, [])

Cargo sees the whole crate, so three misses pass locally and fail only in CI's
Bazel shard (both shipped on 12-04):

* a `#[path = "X"]` helper outside the test's own directory, listed in
  `tests/<name>/`, is in no target: #1969 read
  `couldn't read crates/gx-policy/tests/hbot/harness.rs`.
* a test that calls `ledger::root()`/`ledger::inputs()` or reads a
  `scenarios/<cr>/<name>.scn` path needs the ledger's labels in `data`; #2011
  panicked "repo root" in the sandbox.
* a test that opens the pinned oracle-grammar release (`ogram::default_dir`,
  `ogrm::Release::open`, the `.cards/oracle-grammar` directory) or the shared
  lowered table (`lower::cached`, `lower::verdicts`, `Index::open`) needs
  `card_data` / `census_data`. A release read that handles absence (prints
  `ogram::ABSENT` and returns) is exempt: the release's contract is that such a
  test skips, and it does that in the sandbox too (the ones on main that do are
  listed in tools/static/README.md).

And every target, the `rust_binary`, `rust_library`, `rust_test` and `rust_proc_macro` rules and
each `gx_tests` file: a module file that a listed source declares (`mod x;`, `#[path = "X"]`) is in
that target's `srcs` too. A `srcs` this reader cannot follow is not checked by that rule.

A tools/gate.sh step (`bazel-test-data`, beside `typebits`) and a
tools/orch/preflight.sh check. Exit 1 on any miss. Tests:
tools/static/test_bazel_test_data.py.

The first `#[path]` rule above reads a crate-root `tests/*.rs` and says which `extra_srcs` line to
add; the module rule reads every listed source, resolving a child's attribute from that child's own
directory.

BUILD files are read by a small tolerant parser: the literals `gx_tests` takes
are lists, dicts, strings, `glob(...)` and names of top-level assignments. It
never evaluates a rule; a value it cannot follow reads as unlisted.
"""
import argparse
import fnmatch
import posixpath
import re
import sys
from pathlib import Path

# --------------------------------------------------------------------------
# A tolerant reader for the Starlark subset a BUILD file's `gx_tests` call uses.

_TOKEN = re.compile(
    r"""
    (?P<space>\s+)
  | (?P<comment>\#[^\n]*)
  | (?P<string>"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*')
  | (?P<number>\d+)
  | (?P<name>[A-Za-z_][A-Za-z0-9_]*)
  | (?P<symbol>[][(){},:=.+])
""",
    re.VERBOSE,
)


class Ref:
    """A bare name: a variable, or `ORACLE`/`native.glob` left unevaluated."""

    __slots__ = ("name",)

    def __init__(self, name):
        self.name = name

    def __repr__(self):
        return f"Ref({self.name})"


class Glob:
    """`glob(include, exclude = [...])`: patterns relative to the package."""

    __slots__ = ("include", "exclude")

    def __init__(self, include, exclude=()):
        self.include = list(include)
        self.exclude = list(exclude)


class Call:
    __slots__ = ("fn", "args", "kwargs")

    def __init__(self, fn, args, kwargs):
        self.fn = fn
        self.args = args
        self.kwargs = kwargs

    def __repr__(self):
        return f"Call({self.fn})"


def _unquote(raw):
    body = raw[1:-1]
    out = []
    i = 0
    while i < len(body):
        c = body[i]
        if c == "\\" and i + 1 < len(body):
            n = body[i + 1]
            out.append({"n": "\n", "t": "\t"}.get(n, n))
            i += 2
            continue
        out.append(c)
        i += 1
    return "".join(out)


def _tokenize(text):
    tokens = []
    pos = 0
    while pos < len(text):
        m = _TOKEN.match(text, pos)
        if not m:
            pos += 1
            continue
        pos = m.end()
        kind = m.lastgroup
        if kind in ("space", "comment"):
            continue
        tokens.append((kind, m.group()))
    return tokens


class _Parser:
    """Reads items until the tokens run out; junk is skipped, never raised."""

    def __init__(self, tokens):
        self.tokens = tokens
        self.i = 0

    def peek(self, at=0):
        j = self.i + at
        return self.tokens[j] if j < len(self.tokens) else (None, None)

    def take(self):
        token = self.peek()
        self.i += 1
        return token

    def file(self):
        items = []
        while self.i < len(self.tokens):
            start = self.i
            items.append(self.item())
            if self.i == start:
                self.i += 1
        return items

    def item(self):
        kind, value = self.peek()
        if kind == "name" and self.peek(1)[1] == "=":
            self.i += 2
            return ("assign", value, self.expr())
        return self.expr()

    def expr(self):
        value = self.term()
        while self.peek()[1] == "+":
            self.i += 1
            value = _add(value, self.term())
        return value

    def term(self):
        kind, value = self.take()
        if kind == "string":
            return _unquote(value)
        if kind == "number":
            return int(value)
        if kind == "name":
            if value in ("True", "False", "None"):
                return {"True": True, "False": False, "None": None}[value]
            name = [value]
            while self.peek()[1] == ".":
                self.i += 1
                name.append(self.take()[1])
            dotted = ".".join(name)
            return self.call(dotted) if self.peek()[1] == "(" else Ref(dotted)
        if value == "[":
            return self.sequence("]")
        if value == "{":
            return self.mapping()
        if value == "(":
            inner = self.expr()
            if self.peek()[1] == ")":
                self.i += 1
            return inner
        return None

    def call(self, fn):
        if self.peek()[1] == "(":
            self.i += 1
        args, kwargs = [], {}
        while True:
            kind, value = self.peek()
            if kind is None:
                break
            if value == ")":
                self.i += 1
                break
            if value == ",":
                self.i += 1
                continue
            if kind == "name" and self.peek(1)[1] == "=":
                self.i += 2
                kwargs[value] = self.expr()
                continue
            args.append(self.expr())
        if fn.split(".")[-1] == "glob":
            include = args[0] if args else kwargs.get("include", [])
            return Glob(_strings(include), _strings(kwargs.get("exclude", [])))
        return Call(fn, args, kwargs)

    def sequence(self, close):
        out = []
        while True:
            kind, value = self.peek()
            if kind is None:
                break
            if value == close:
                self.i += 1
                break
            if value == ",":
                self.i += 1
                continue
            out.append(self.expr())
        return out

    def mapping(self):
        out = {}
        while True:
            kind, value = self.peek()
            if kind is None:
                break
            if value == "}":
                self.i += 1
                break
            if value == ",":
                self.i += 1
                continue
            key = self.expr()
            if self.peek()[1] == ":":
                self.i += 1
                value = self.expr()
                if isinstance(key, (str, int)):
                    out[key] = value
            elif isinstance(key, (str, int)):
                out[key] = None
        return out


def _add(left, right):
    if isinstance(left, list) and isinstance(right, list):
        return left + right
    if isinstance(left, (list, Glob)) and isinstance(right, (list, Glob)):
        return [left, right]
    if isinstance(left, dict) and isinstance(right, dict):
        merged = dict(left)
        merged.update(right)
        return merged
    return Ref("+")


def _strings(value):
    """A list literal's strings; anything else is not a listing we can read."""
    if isinstance(value, str):
        return [value]
    if isinstance(value, list):
        out = []
        for item in value:
            out.extend(_strings(item))
        return out
    return []


def _globs(value):
    """The `(include, exclude)` pattern pairs a listing value holds."""
    if isinstance(value, Glob):
        return [(value.include, value.exclude)]
    if isinstance(value, str):
        return [([value], [])]
    if isinstance(value, list):
        out = []
        for item in value:
            out.extend(_globs(item))
        return out
    return []


def _resolve(value, env, depth=0):
    """Follow `name = ...` assignments a few levels (LEDGER_DATA, DEPS)."""
    while isinstance(value, Ref) and depth < 4:
        value = env.get(value.name)
        depth += 1
    return value


def _segment_match(pattern, parts):
    if not pattern:
        return not parts
    head = pattern[0]
    if head == "**":
        return any(_segment_match(pattern[1:], parts[i:]) for i in range(len(parts) + 1))
    if not parts:
        return False
    return fnmatch.fnmatchcase(parts[0], head) and _segment_match(pattern[1:], parts[1:])


def _match(pattern, path):
    """Bazel glob semantics: `*` stays in one directory, `**` spans any."""
    return _segment_match(
        pattern.strip("/").split("/"),
        path.strip("/").split("/"),
    )


def _covers(value, path):
    for include, exclude in _globs(value):
        if any(_match(p, path) for p in include) and not any(_match(p, path) for p in exclude):
            return True
    return False


def _calls(value, name, depth=0):
    """Every `name(...)` reachable from an expression tree."""
    found = []
    if depth > 6:
        return found
    if isinstance(value, Call):
        if value.fn.split(".")[-1] == name:
            found.append(value)
        for arg in value.args:
            found.extend(_calls(arg, name, depth + 1))
        for kwarg in value.kwargs.values():
            found.extend(_calls(kwarg, name, depth + 1))
    elif isinstance(value, dict):
        for key, item in value.items():
            found.extend(_calls(key, name, depth + 1))
            found.extend(_calls(item, name, depth + 1))
    elif isinstance(value, list):
        for item in value:
            found.extend(_calls(item, name, depth + 1))
    return found


def _build(text):
    """(the first `gx_tests` call, the file's top-level assignments)."""
    items = _Parser(_tokenize(text)).file()
    env = {}
    for item in items:
        if isinstance(item, tuple) and len(item) == 3 and item[0] == "assign":
            env[item[1]] = item[2]
    for item in items:
        found = _calls(item, "gx_tests")
        if found:
            return found[0], env
    return None, env


# --------------------------------------------------------------------------
# What a test source reads.

# `#[path = "X"]` on a `mod`: X is relative to the file's directory (tests/).
PATH_ATTR = re.compile(r"#\s*\[\s*path\s*=\s*\"([^\"]+)\"\s*\]")

# The ledger's repo root and inputs, and a scenario file read by path.
LEDGER_USE = re.compile(r"\bledger::root\b|\bledger::inputs\b|\"scenarios/")

# The pinned oracle-grammar release: the lookups that return a directory.
CARD_USE = re.compile(
    r"\bogram::default_dir\b|\bogram::locate\s*\(|\bogram::Release::open\b"
    r"|\"\.cards/oracle-grammar\""
)
# Every skip path prints this constant, so its presence means the test tolerates
# an absent release (the release's documented contract) instead of panicking.
CARD_GUARD = re.compile(r"\bABSENT\b")

# The shared lowered table read through the cache (tools/build/tests.bzl).
CENSUS_USE = re.compile(r"\blower::cached\b|\bcached_with_verdicts\b|\blower::verdicts\b|\bIndex::open\b")


def _strip_comments(text):
    """Drop `//` comments, so a path named in a doc block is not a read."""
    out = []
    for line in text.splitlines():
        quote = False
        escaped = False
        cut = len(line)
        for i, c in enumerate(line):
            if escaped:
                escaped = False
                continue
            if quote and c == "\\":
                escaped = True
                continue
            if c == '"':
                quote = not quote
                continue
            if not quote and c == "/" and line[i + 1:i + 2] == "/":
                cut = i
                break
        out.append(line[:cut])
    return "\n".join(out)


def _problems(rel, build_rel, name, source, entries):
    """The listing each read of `source` needs and the BUILD file does not have."""
    misses = []
    own = Glob([f"tests/{name}/**/*.rs"])
    extra = _get(entries.get("extra_srcs"), name)
    for target in sorted(set(PATH_ATTR.findall(source))):
        resolved = posixpath.normpath(posixpath.join("tests", target))
        if _covers(own, resolved) or _covers(extra, resolved):
            continue
        misses.append(
            f'{rel}: missing extra_srcs["{name}"] = ["{resolved}"] in {build_rel}'
            f" ({resolved} is not in the test's srcs)"
        )
    if LEDGER_USE.search(source) and name not in _entry_names(entries.get("data")):
        misses.append(
            f'{rel}: missing data["{name}"] = LEDGER_DATA in {build_rel}'
            " (the ledger root and scenarios/ are not in the sandbox)"
        )
    guard = bool(CARD_GUARD.search(source))
    if not guard and CARD_USE.search(source) and name not in _strings(entries.get("card_data")):
        misses.append(
            f'{rel}: missing card_data "{name}" in {build_rel}'
            " (the pinned release is not in the sandbox)"
        )
    if not guard and CENSUS_USE.search(source) and name not in _strings(entries.get("census_data")):
        misses.append(
            f'{rel}: missing census_data "{name}" in {build_rel}'
            " (the shared lowered table is not in the sandbox)"
        )
    return misses


def _get(value, key):
    """A dict entry (a `data`/`extra_srcs` map) by name, else nothing."""
    if isinstance(value, dict):
        return value.get(key)
    return None


def _entry_names(value):
    if isinstance(value, dict):
        return {key for key in value if isinstance(key, str)}
    return set(_strings(value))


# A `mod` item, with its `#[path]` when it has one; other attributes may sit between.
MOD = re.compile(
    r"(?:#\s*\[\s*path\s*=\s*\"([^\"]+)\"\s*\]\s*(?:#\s*\[[^\]]*\]\s*)*)?"
    r"\b(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;"
)
RULES = ("rust_binary", "rust_library", "rust_test", "rust_proc_macro")


def _candidates(rel, path, name, root):
    """Where the module `name` declared in `rel` can live (the package-relative paths). `root`: the
    file may be its target's crate root, whose modules sit beside it; a test file is never one (it
    is a module of the bundle's root)."""
    here = posixpath.dirname(rel)
    if path:
        return [posixpath.normpath(posixpath.join(here, path))]
    stem = posixpath.basename(rel)[: -len(".rs")]
    nested = posixpath.join(here, stem)
    dirs = [here] if stem in ("lib", "main", "mod") else ([here, nested] if root else [nested])
    found = [posixpath.join(d, c) for d in dirs for c in (name + ".rs", name + "/mod.rs")]
    return [c for c in found if c != rel]


def _modules(crate):
    """[(package-relative path, [(`#[path]` or "", module name)])] for the files that declare one."""
    out = []
    for file in sorted(crate.rglob("*.rs")):
        found = MOD.findall(_strip_comments(file.read_text()))
        if found:
            out.append((file.relative_to(crate).as_posix(), found))
    return out


def _unlisted(crate, modules, srcs, root):
    """(file, module name, the file it is, whether by `#[path]`) for every module a source in `srcs`
    declares whose file `srcs` does not hold."""
    for rel, found in modules:
        if not _covers(srcs, rel):
            continue
        for path, name in found:
            there = [c for c in _candidates(rel, path, name, root) if (crate / c).is_file()]
            if there and not any(_covers(srcs, c) for c in there):
                yield rel, name, there[0], bool(path)


def unlisted_modules(crate, build_rel, items, env):
    """Every module file a Bazel target's listed sources declare and its `srcs` do not hold (#6694).

    Bazel puts in the sandbox what `srcs` lists and no more, while Cargo follows `#[path]` and
    `mod` anywhere, so such a file builds locally and breaks only the Bazel group. The targets are
    the `rust_*` rules and, for `gx_tests`, each test file with its own directory and `extra_srcs`.
    """
    targets = []
    for call in (c for item in items for rule in RULES for c in _calls(item, rule)):
        srcs = _resolve(call.kwargs.get("srcs"), env)
        if srcs is not None:
            targets.append((call.kwargs.get("name"), srcs, True))
    for call in (c for item in items for c in _calls(item, "gx_tests")):
        extra = _resolve(call.kwargs.get("extra_srcs"), env)
        for test in sorted(crate.glob("tests/*.rs")):
            if test.name == "main.rs":  # Cargo's root; Bazel never compiles it
                continue
            own = Glob([f"tests/{test.name}", f"tests/{test.stem}/**/*.rs"])
            targets.append((test.stem, [own, _get(extra, test.stem)], False))
    misses = []
    modules = _modules(crate)
    for target, srcs, root in targets:
        for rel, name, there, by_path in _unlisted(crate, modules, srcs, root):
            # `_problems` already names a `#[path]` of a crate-root test file.
            if not root and by_path and posixpath.dirname(rel) == "tests":
                continue
            misses.append(
                f"{(crate / rel).relative_to(crate.parent.parent)}: module `{name}` is "
                f"{there}, which is not in the srcs of \"{target}\" in {build_rel}"
            )
    return misses


def scan(root):
    """Return `file: missing <listing> in <BUILD>` for every miss under root."""
    root = Path(root)
    misses = []
    for build in sorted(root.glob("crates/*/BUILD.bazel")):
        text = build.read_text()
        crate = build.parent
        items = _Parser(_tokenize(text)).file()
        call, _env = _build(text)
        misses.extend(unlisted_modules(crate, build.relative_to(root), items, _env))
        if call is None:
            continue
        entries = {key: _resolve(value, _env) for key, value in call.kwargs.items()}
        for test in sorted(crate.glob("tests/*.rs")):
            misses.extend(
                _problems(
                    test.relative_to(root),
                    build.relative_to(root),
                    test.stem,
                    _strip_comments(test.read_text()),
                    entries,
                )
            )
    return misses


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--root", default=str(Path(__file__).resolve().parents[2]))
    misses = scan(ap.parse_args(argv).root)
    for miss in misses:
        print(f"bazel-test-data: {miss}")
    if misses:
        print(
            f"bazel-test-data: {len(misses)} miss(es): a run under Cargo cannot see these,"
            " the Bazel target cannot either"
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
