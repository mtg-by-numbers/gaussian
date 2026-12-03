#!/usr/bin/env python3
"""The oracle_grammar repository rule refuses a relative release directory.

Runs without card data under `python3 -I`:
- extracts `_require_abs` from `tools/build/oracle.bzl` and runs it as Python
  (the Starlark file stays inside the Python syntax subset for this helper),
  so the check is the rule's own code and not a copy of it,
- checks that `_oracle_grammar_impl` guards both `GX_ORACLE_DIR` and
  `GX_CARD_DATA` and does so before it reads any file out of the release
  directory, and
- checks that a relative path is refused while an absolute one and an empty
  one pass.

Why: a relative `repository_ctx.path(...)` resolves against the external
repository's output directory, not the workspace root or the caller's cwd, so
`GX_ORACLE_DIR=.cards/oracle-grammar` silently found no release (and
`PRESENT = False`) and `GX_CARD_DATA=./cards-cache` would emit broken relative
symlinks. See `tools/build/oracle.bzl`'s module docstring.
"""

import pathlib
import unittest


def repo_root() -> pathlib.Path:
    cwd = pathlib.Path.cwd()
    if (cwd / "tools/build/oracle.bzl").is_file():
        return cwd
    here = pathlib.Path(__file__).resolve()
    for parent in here.parents:
        if (parent / "tools/build/oracle.bzl").is_file():
            return parent
    raise RuntimeError(f"cannot locate workspace root from {here}")


def extract_impl(text: str, name: str) -> str:
    """The whole `def <name>(...)` block of a Starlark file, by indentation."""
    lines = text.splitlines()
    start = next(
        (i for i, line in enumerate(lines) if line.startswith(f"def {name}(")),
        None,
    )
    if start is None:
        raise AssertionError(f"oracle.bzl has no `def {name}(`")
    indent = len(lines[start]) - len(lines[start].lstrip())
    end = start + 1
    while end < len(lines):
        line = lines[end]
        if line.strip() and len(line) - len(line.lstrip()) <= indent:
            break
        end += 1
    return "\n".join(lines[start:end]) + "\n"


def starlark_function(text: str, name: str):
    """`def <name>` from the Starlark text, compiled and returned as Python.

    The guard is plain control flow over a string, which is the same in
    Starlark and Python; `fail` is the only builtin it needs and is provided.
    """

    def fail(message):
        raise AssertionError(message)

    namespace = {"fail": fail}
    source = extract_impl(text, name)
    exec(compile(source, "tools/build/oracle.bzl", "exec"), namespace)  # noqa: S102
    fn = namespace.get(name)
    if not callable(fn):
        raise AssertionError(f"`{name}` did not define a callable")
    return fn


class OraclePathTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.root = repo_root()
        cls.bzl_path = cls.root / "tools/build/oracle.bzl"
        cls.bzl_text = cls.bzl_path.read_text(encoding="utf-8")

    def test_relative_release_directories_are_refused(self) -> None:
        guard = starlark_function(self.bzl_text, "_require_abs")
        for var, val in (
            ("GX_ORACLE_DIR", ".cards/oracle-grammar"),
            ("GX_CARD_DATA", "./cards-cache"),
            ("GX_ORACLE_DIR", "cards"),
            ("GX_CARD_DATA", "../cards"),
        ):
            with self.assertRaises(AssertionError, msg=f"{var}={val} must be refused") as caught:
                guard(var, val)
            message = str(caught.exception)
            self.assertIn(var, message, f"the message names the variable: {message}")
            self.assertIn("absolute path", message, f"the message says what is wanted: {message}")

    def test_absolute_and_unset_release_directories_pass(self) -> None:
        guard = starlark_function(self.bzl_text, "_require_abs")
        for val in ("/", "/home/someone/.cache/gaussian/oracle-grammar", ""):
            self.assertEqual(guard("GX_ORACLE_DIR", val), val)

    def test_both_environment_variables_are_guarded_before_the_release_is_read(self) -> None:
        impl = extract_impl(self.bzl_text, "_oracle_grammar_impl")
        # The guard runs before any file of the release is resolved: a
        # repository_ctx.path on a relative directory is the bug.
        read = impl.find("repository_ctx.path(release_dir")
        self.assertGreater(read, 0, "_oracle_grammar_impl must resolve release files")
        # And it guards the environment variables as read (a caller sets the
        # raw value, not a joined path), each right after its getenv.
        for var in ("GX_ORACLE_DIR", "GX_CARD_DATA"):
            getenv_at = impl.find(f'getenv("{var}"')
            self.assertGreaterEqual(getenv_at, 0, f"oracle.bzl no longer reads {var}")
            guard_at = impl.find(f'_require_abs("{var}"')
            self.assertGreaterEqual(
                guard_at,
                0,
                f"_oracle_grammar_impl must guard {var} with _require_abs",
            )
            self.assertLess(getenv_at, guard_at, f"{var} is guarded after it is read")
            self.assertLess(
                guard_at,
                read,
                f"{var}'s guard must run before repository_ctx.path(release_dir ...)",
            )


if __name__ == "__main__":
    unittest.main()
