"""Tests for tools/ci/scope.py: the crate scope of a diff.

    python3 -m unittest tools/ci/test_scope.py

The graph tests run on a fixture `cargo metadata` document; the last class reads the real workspace
(`cargo metadata --offline`, nothing is built).
"""
import os
import re
import shutil
import sys
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, HERE)
import scope  # noqa: E402

SPIKE = os.path.join(ROOT, ".spike")


def scratch():
    os.makedirs(SPIKE, exist_ok=True)
    return tempfile.mkdtemp(dir=SPIKE)


def fake_meta(root, edges):
    """A cargo-metadata document: {crate: [crates it depends on]}, all at crates/<name>."""
    pk = [{"id": n, "name": n, "source": None, "manifest_path": os.path.join(root, "crates", n, "Cargo.toml")}
          for n in edges]
    pk.append({"id": "ext", "name": "ext", "source": "registry+x", "manifest_path": "/x/Cargo.toml"})
    nodes = [{"id": n, "deps": [{"pkg": d} for d in ds]} for n, ds in edges.items()]
    nodes.append({"id": "ext", "deps": []})
    return {"packages": pk, "resolve": {"nodes": nodes}}


def write(root, rel, text=""):
    p = os.path.join(root, rel)
    os.makedirs(os.path.dirname(p), exist_ok=True)
    with open(p, "w") as fh:
        fh.write(text)


class Globs(unittest.TestCase):
    def test_segments(self):
        m = scope.glob_match
        self.assertTrue(m("crates/*/tests/census*", "crates/gx-compile/tests/census.counts"))
        self.assertFalse(m("crates/*/tests/census*", "crates/gx-compile/tests/sub/census.counts"))
        self.assertFalse(m("crates/*/tests/census*", "crates/gx-compile/src/census.rs"))
        self.assertTrue(m("tools/static/baseline/*", "tools/static/baseline/ratchet.txt"))
        self.assertFalse(m("tools/static/baseline/*", "tools/static/baseline/a/b.txt"))

    def test_double_star(self):
        m = scope.glob_match
        self.assertTrue(m("crates/**/conformance.rs", "crates/gx-encode/tests/conformance.rs"))
        self.assertTrue(m("crates/**/conformance.rs", "crates/conformance.rs"))
        self.assertTrue(m("crates/**/conformance.rs", "crates/a/b/c/conformance.rs"))
        self.assertFalse(m("crates/**/conformance.rs", "crates/a/conformance.rs.bak"))
        self.assertFalse(m("crates/**/conformance.rs", "docs/a/conformance.rs"))
        self.assertTrue(m("scenarios/**/*.scn", "scenarios/a/b/c.scn"))
        self.assertTrue(m("scenarios/**/*.scn", "scenarios/c.scn"))

    def test_exact_and_class(self):
        self.assertTrue(scope.glob_match("deny.toml", "deny.toml"))
        self.assertFalse(scope.glob_match("deny.toml", "x/deny.toml"))
        self.assertTrue(scope.glob_match("a/[bc]?.rs", "a/cd.rs"))
        self.assertFalse(scope.glob_match("a/[bc]?.rs", "a/dd.rs"))

    def test_pattern_kinds(self):
        self.assertTrue(scope.pat_hit("docs/rules/", "docs/rules/a.md"))
        self.assertFalse(scope.pat_hit("docs/rules/", "docs/rulesx/a.md"))
        self.assertTrue(scope.pat_hit("docs/rules/*.md", "docs/rules/a.md"))
        self.assertTrue(scope.pat_hit("tools/spike/cr-ids.txt", "tools/spike/cr-ids.txt"))
        self.assertFalse(scope.pat_hit("tools/spike/cr-ids.txt", "tools/spike/cr-ids.txt2"))

    def test_global_inputs(self):
        for p in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".cargo/config.toml", "MODULE.bazel",
                  "MODULE.bazel.lock", "BUILD.bazel", ".bazelrc", ".bazelversion", "tools/build/tests.bzl",
                  "tools/gen/layouts.py", "alloc/signoffs.toml", "tools/cards/x.py", "tools/toolchain.toml",
                  "clippy.toml"):
            self.assertTrue(scope.is_global(p), p)
        for p in ("crates/gx-core/Cargo.toml", "docs/README.md", "tools/ci/scope.py", "ops/x.sh",
                  ".github/workflows/gate.yml", "tools/buildx/a", "Cargo.toml.bak"):
            self.assertFalse(scope.is_global(p), p)

    def test_pattern_global(self):
        self.assertTrue(scope.pattern_global("tools/gen/**/*.py"))
        self.assertTrue(scope.pattern_global("alloc/signoffs.toml"))
        self.assertFalse(scope.pattern_global("docs/rules/*.md"))
        self.assertFalse(scope.pattern_global("*.md"))


class Graph(unittest.TestCase):
    EDGES = {"a": [], "b": ["a"], "c": ["b"], "d": ["a"], "e": []}

    def setUp(self):
        self.root = scratch()
        self.addCleanup(shutil.rmtree, self.root, True)
        for n in self.EDGES:
            write(self.root, f"crates/{n}/BUILD.bazel", "")
        self.meta = fake_meta(self.root, self.EDGES)
        self.model = scope.build(self.meta, self.root)

    def test_crate_dirs_skip_external(self):
        self.assertEqual(scope.crate_dirs(self.meta, self.root)["b"], "crates/b")
        self.assertNotIn("ext", scope.crate_dirs(self.meta, self.root))

    def test_rdeps_transitive(self):
        r = scope.rdeps(self.meta)
        self.assertEqual(r["a"], {"b", "c", "d"})
        self.assertEqual(r["b"], {"c"})
        self.assertEqual(r["c"], set())
        self.assertEqual(r["e"], set())

    def test_rdeps_any_kind_and_cycle(self):
        meta = fake_meta(self.root, {"a": ["b"], "b": ["a"]})
        r = scope.rdeps(meta)
        self.assertEqual(r, {"a": {"b"}, "b": {"a"}})
        self.assertNotIn("a", r["a"])
        self.assertNotIn("b", r["b"])

    def test_own_and_affected(self):
        f = ["crates/b/src/lib.rs"]
        self.assertEqual(scope.own(f, self.model), ["b"])
        self.assertEqual(scope.affected(f, self.model), ["b", "c"])
        self.assertEqual(scope.affected(["crates/a/tests/x.rs", "crates/e/src/y.rs"], self.model),
                         ["a", "b", "c", "d", "e"])

    def test_classify(self):
        r = scope.classify(["crates/c/src/x.rs", "docs/a.md", "tools/x.py", "ops/y.sh"], self.model)
        self.assertEqual(r, {"own": ["c"], "affected": ["c"], "checked": ["c"], "global": False, "other": 3})

    def test_nothing_touched(self):
        r = scope.classify(["docs/a.md", ".github/workflows/gate.yml"], self.model)
        self.assertEqual(r, {"own": [], "affected": [], "checked": [], "global": False, "other": 2})
        self.assertEqual(scope.bazel_patterns(r, self.model, "own"), [])
        self.assertEqual(scope.classify([], self.model)["own"], [])

    def test_global_is_everything(self):
        r = scope.classify(["Cargo.lock", "docs/a.md"], self.model)
        everything = sorted(self.EDGES)
        self.assertEqual((r["own"], r["affected"], r["global"]), (everything, everything, True))
        self.assertEqual(scope.bazel_patterns(r, self.model, "own"), ["//..."])

    def test_bazel_patterns(self):
        r = scope.classify(["crates/b/src/lib.rs"], self.model)
        self.assertEqual(scope.bazel_patterns(r, self.model, "own"), ["//crates/b/..."])
        self.assertEqual(scope.bazel_patterns(r, self.model, "affected"), ["//crates/b/...", "//crates/c/..."])


class Outside(unittest.TestCase):
    """The inputs a crate reads from outside its directory are derived from its own files."""

    def setUp(self):
        self.root = scratch()
        self.addCleanup(shutil.rmtree, self.root, True)
        r = self.root
        write(r, "BUILD.bazel", 'filegroup(\n    name = "docs",\n    srcs = glob(["docs/x/*.md"]) + ["docs/y.txt"],\n)\n'
                                'filegroup(name = "alias", srcs = [":docs"])\n')
        write(r, "data/BUILD.bazel", '# a comment with "//not:a_label"\nfilegroup(name = "all", srcs = glob(["**/*.dat"]))\n')
        write(r, "alloc/signoffs.toml")
        write(r, "docs/x/a.md")
        write(r, "docs/y.txt")
        write(r, "docs/z/keep.txt")
        write(r, "tools/gen/helper.rs", 'fn f(root: &Path) { root.join("docs/z"); root.join("a.py"); root.join("../x"); }\n')
        write(r, "crates/c1/BUILD.bazel", 'load("//tools/build:t.bzl", "t")\nX = ["//:docs", "//data:all", "//:alias"]\n'
                                          'Y = ["//alloc:signoffs.toml", "//visibility:public"]\n')
        write(r, "crates/c2/BUILD.bazel", 'X = ["//crates/c1:lib"]\n')
        write(r, "crates/c2/build.rs", 'include!("../../tools/gen/helper.rs");\nconst P: &str = "../../docs/y.txt";\n')
        write(r, "crates/c2/src/lib.rs", 'const S: &str = include_str!("../../../docs/x/a.md");\nconst T: &str = include_str!("../tests/t.txt");\n')
        write(r, "crates/c3/BUILD.bazel", 'X = ["//new_dir:thing", "//docs:y.txt"]\n')
        self.meta = fake_meta(r, {"c1": [], "c2": ["c1"], "c3": []})
        self.crates = scope.crate_dirs(self.meta, r)
        self.items = scope.outside_items(r, self.crates)

    def status(self, crate, item):
        got = [i for i in self.items if i["crate"] == crate and i["item"] == item]
        self.assertEqual(len(got), 1, (crate, item, got))
        return got[0]

    def test_labels_resolve_through_filegroups(self):
        self.assertEqual(self.status("c1", "//:docs")["patterns"], ["docs/x/*.md", "docs/y.txt"])
        self.assertEqual(self.status("c1", "//:alias")["patterns"], ["docs/x/*.md", "docs/y.txt"])
        self.assertEqual(self.status("c1", "//data:all")["patterns"], ["data/**/*.dat"])
        self.assertEqual(self.status("c1", "//:docs")["status"], "mapped")

    def test_global_and_skipped_labels(self):
        self.assertEqual(self.status("c1", "//alloc:signoffs.toml")["status"], "global")
        self.assertEqual(self.status("c1", "//tools/build:t.bzl")["status"], "unresolved")
        self.assertFalse([i for i in self.items if i["item"] in ("//not:a_label", "//visibility:public", "//crates/c1:lib")])

    def test_paths_of_build_script_and_includes(self):
        self.assertEqual(self.status("c2", "tools/gen/helper.rs")["status"], "global")
        self.assertEqual(self.status("c2", "docs/y.txt")["patterns"], ["docs/y.txt"])
        self.assertEqual(self.status("c2", "docs/x/a.md")["source"], "include")
        self.assertEqual(self.status("c2", "docs/z")["patterns"], ["docs/z/"])
        self.assertEqual(self.status("c2", "docs/z")["source"], "build.rs-included")
        self.assertFalse([i for i in self.items if i["crate"] == "c2" and i["item"] in ("a.py", "../x", "tests/t.txt")])

    def test_unknown_outside_label_is_unresolved(self):
        self.assertEqual(self.status("c3", "//new_dir:thing")["status"], "unresolved")
        self.assertEqual(self.status("c3", "//docs:y.txt")["status"], "mapped")

    def test_map_drives_own(self):
        bad = {i["item"] for i in self.items if i["status"] == "unresolved"}
        self.assertEqual(bad, {"//tools/build:t.bzl", "//new_dir:thing"})
        model = {"crates": self.crates, "rdeps": scope.rdeps(self.meta), "outside": scope.outside_map(self.items),
                 "items": self.items}
        self.assertEqual(scope.own(["docs/x/b.md"], model), ["c1"])
        self.assertEqual(scope.own(["docs/y.txt"], model), ["c1", "c2", "c3"])
        self.assertEqual(scope.own(["docs/z/keep.txt"], model), ["c2"])
        self.assertEqual(scope.own(["data/deep/a.dat"], model), ["c1"])
        self.assertEqual(scope.own(["data/deep/a.txt"], model), [])
        self.assertEqual(scope.affected(["docs/y.txt"], model), ["c1", "c2", "c3"])


class RealTree(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.meta = scope.paths.load_meta(ROOT)
        cls.model = scope.build(cls.meta, ROOT)

    def test_no_outside_input_is_unresolved(self):
        bad = [(i["crate"], i["item"]) for i in self.model["items"] if i["status"] == "unresolved"]
        self.assertEqual(bad, [], "an outside input is neither global nor mapped: add it to GLOBAL or fix its label")

    def test_every_outside_label_is_found(self):
        found = {(i["crate"], i["item"]) for i in self.model["items"]}
        for name, d in self.model["crates"].items():
            b = os.path.join(ROOT, d, "BUILD.bazel")
            if not os.path.isfile(b):
                continue
            with open(b) as fh:
                text = scope.strip_comments(fh.read())
            for lab in re.findall(r"\"(//[^\"]*)\"", text):
                if lab.startswith("//crates/") or lab.startswith("//visibility:"):
                    continue
                self.assertIn((name, lab), found)

    def test_every_escaping_path_is_found(self):
        found = {(i["crate"], i["item"]) for i in self.model["items"]}
        pat = re.compile(r"include(?:_str|_bytes)?!\(\s*\"(\.\./[^\"]+)\"")
        for name, d in self.model["crates"].items():
            for dp, _, fs in os.walk(os.path.join(ROOT, d)):
                for f in fs:
                    if not f.endswith(".rs"):
                        continue
                    with open(os.path.join(dp, f), errors="replace") as fh:
                        lits = pat.findall(fh.read())
                    for lit in lits:
                        tgt = os.path.relpath(os.path.normpath(os.path.join(dp, lit)), ROOT)
                        rel = os.path.relpath(os.path.join(dp, f), os.path.join(ROOT, d))
                        if not tgt.startswith(d + os.sep) and (rel.startswith("src" + os.sep) or rel == "build.rs"):
                            self.assertIn((name, tgt), found, (f, lit))

    def test_known_mappings(self):
        m = self.model
        self.assertIn("gx-scenario", scope.own(["scenarios/a/b.scn"], m))
        self.assertEqual({"gx-prog", "gx-scenario"} - set(scope.own(["docs/rules/106-mana.md"], m)), set())
        self.assertEqual({"gx-state", "gx-prog", "gx-blob"} - set(scope.own(["docs/hld/layouts/x.toml"], m)), set())
        self.assertEqual({"gx-state", "gx-prog", "gx-blob"} - set(scope.own(["docs/hld/spec/x.toml"], m)), set())
        self.assertIn("gx-prog", scope.own(["docs/hld/15-everything-in.md"], m))

    def test_global_and_other(self):
        n = len(self.model["crates"])
        r = scope.classify(["Cargo.lock"], self.model)
        self.assertTrue(r["global"])
        self.assertEqual((len(r["own"]), len(r["affected"])), (n, n))
        r = scope.classify(["README.md", "tools/ci/scope.py", "ops/x"], self.model)
        self.assertEqual((r["own"], r["global"], r["other"]), ([], False, 3))

    def test_dependents_come_from_cargo(self):
        r = scope.rdeps(self.meta)
        self.assertEqual(set(r), set(self.model["crates"]))
        for n, deps in r.items():
            self.assertNotIn(n, deps)
        a = scope.affected(["crates/gx-alloc/src/lib.rs"], self.model)
        self.assertIn("gx-core", a)
        self.assertEqual(scope.own(["crates/gx-core/src/lib.rs"], self.model), ["gx-core"])

    def test_an_engine_change_leaves_the_players_to_main(self):
        r = scope.classify(["crates/gx-core/src/lib.rs"], self.model)
        self.assertEqual(set(r["affected"]) - set(r["checked"]), set(scope.PLAYERS) & set(r["affected"]))
        self.assertLessEqual({"gx-core", "gx-scenario", "gx-bench"}, set(r["checked"]))
        r = scope.classify(["crates/gx-core/src/lib.rs", "crates/gx-search/src/lib.rs"], self.model)
        self.assertIn("gx-search", r["checked"])
        self.assertEqual(scope.checked(["Cargo.lock"], self.model), sorted(self.model["crates"]))

    def test_no_engine_crate_needs_a_player(self):
        engine = {"gx-state", "gx-prog", "gx-view", "gx-core", "gx-ir", "gx-front", "gx-compile", "gx-blob"}
        r = scope.rdeps(self.meta)
        for n in scope.PLAYERS:
            self.assertEqual(r[n] & engine, set(), n)

    def test_cli_since_unreadable_is_global(self):
        import io
        import contextlib
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            rc = scope.main(["--since", "no-such-ref-here", "--bazel-tests", "own"])
        self.assertEqual(rc, 0)
        self.assertEqual(out.getvalue().split(), ["//..."])
        self.assertIn("cannot read the diff", err.getvalue())


if __name__ == "__main__":
    unittest.main()
