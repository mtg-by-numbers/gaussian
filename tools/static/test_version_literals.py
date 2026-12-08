"""Tests for tools/static/version_literals.py (#2741)."""
import collections
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import version_literals  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

# Sites a pending PR removes (none now): file -> number of restated literals. The real-tree
# test fails on a site outside this list or a count above its entry. An entry
# with fewer sites, or none, only prints `stale, remove me` (one-sided, like the
# ratchet), so a PR that removes sites may land first. It only shrinks.
KNOWN = {}


class Forms(unittest.TestCase):
    def hits(self, src):
        return version_literals.scan(src)

    def test_path_then_literal(self):
        self.assertEqual(self.hits('fn t() {\n    assert_eq!(casting::VERSION, "casting/6");\n}'), [2])

    def test_literal_then_path(self):
        self.assertEqual(self.hits('assert_eq!("casting/6", casting::VERSION);'), [1])

    def test_field_form(self):
        self.assertEqual(self.hits('assert_eq!(f.version, "cda/7");'), [1])

    def test_literal_then_field(self):
        self.assertEqual(self.hits('assert_eq!("cda/7", f.version);'), [1])

    def test_wrapped_over_lines(self):
        src = 'assert_eq!(\n    player_rule::VERSION,\n    "player_rule/1"\n);'
        self.assertEqual(self.hits(src), [1])

    def test_ref_and_call_receiver(self):
        self.assertEqual(self.hits('assert_eq!(&frag().version, "mana/6");'), [1])

    def test_message_argument_still_caught(self):
        self.assertEqual(self.hits('assert_eq!(rule::VERSION, "rule/8", "bumped");'), [1])

    def test_two_sites_two_lines(self):
        src = 'assert_eq!(a::VERSION, "a/1");\nlet x = 1;\nassert_eq!(b.version, "b/2");'
        self.assertEqual(self.hits(src), [1, 3])

    def test_const_comparison_is_fine(self):
        self.assertEqual(self.hits("assert_eq!(f.version, casting::VERSION);"), [])

    def test_other_literals_are_fine(self):
        self.assertEqual(self.hits('assert_eq!(f.name, "casting/6");\nassert_eq!(x, "a/1");'), [])

    def test_version_without_slash_number_is_fine(self):
        self.assertEqual(self.hits('assert_eq!(f.version, "latest");'), [])

    def test_const_definition_is_fine(self):
        self.assertEqual(self.hits('pub const VERSION: &str = "casting/6";'), [])


class Restated(unittest.TestCase):
    SRC = 'pub const VERSION: &str = "cache/12";\n#[cfg(test)]\nmod t {\n    fn a() { check("cache/12"); }\n}\n'

    def hits(self, files):
        return version_literals.scan_restated(files)

    def test_unit_test_restating_const_fails(self):
        self.assertEqual(self.hits({"crates/x/src/a.rs": self.SRC}), [("crates/x/src/a.rs", 4)])

    def test_integration_test_in_other_crate_fails(self):
        files = {
            "crates/x/src/a.rs": "pub const VERSION: &str = \"cache/12\";\n",
            "crates/y/tests/t.rs": 'fn a() { f("cache/12"); }\n',
        }
        self.assertEqual(self.hits(files), [("crates/y/tests/t.rs", 1)])

    def test_pin_const_counts(self):
        files = {
            "crates/x/src/a.rs": 'const SCHEMA_PIN: &str = "abc123def";\n',
            "crates/x/tests/t.rs": 'fn a() { assert_eq!(h(), "abc123def"); }\n',
        }
        self.assertEqual(self.hits(files), [("crates/x/tests/t.rs", 1)])

    def test_literal_outside_tests_is_fine(self):
        files = {"crates/x/src/a.rs": self.SRC.split("#[cfg")[0] + 'fn b() { f("cache/12"); }\n'}
        self.assertEqual(self.hits(files), [])

    def test_const_use_in_test_is_fine(self):
        files = {
            "crates/x/src/a.rs": "pub const VERSION: &str = \"cache/12\";\n",
            "crates/y/tests/t.rs": "fn a() { f(x::VERSION); }\n",
        }
        self.assertEqual(self.hits(files), [])

    def test_short_value_is_ignored(self):
        files = {
            "crates/x/src/a.rs": 'const HEADER_VERSION: &str = "2";\n',
            "crates/x/tests/t.rs": 'fn a() { f("2"); }\n',
        }
        self.assertEqual(self.hits(files), [])

    def test_test_only_const_is_not_a_source(self):
        files = {"crates/x/tests/t.rs": 'const PIN: &str = "# ids\\n1\\n";\nfn a() { f("# ids\\n1\\n"); }\n'}
        self.assertEqual(self.hits(files), [])


def judge(found, known):
    """(new, stale): files over their allowance, and entries with fewer sites."""
    new = sorted(f for f, n in found.items() if n > known.get(f, 0))
    stale = sorted(f for f, n in known.items() if found.get(f, 0) < n)
    return new, stale


class Judge(unittest.TestCase):
    def test_new_file_fails(self):
        self.assertEqual(judge({"a.rs": 1}, {}), (["a.rs"], []))

    def test_count_above_known_fails(self):
        self.assertEqual(judge({"a.rs": 2}, {"a.rs": 1}), (["a.rs"], []))

    def test_fewer_is_stale_only(self):
        self.assertEqual(judge({"a.rs": 1}, {"a.rs": 2}), ([], ["a.rs"]))

    def test_gone_is_stale_only(self):
        self.assertEqual(judge({}, {"a.rs": 1}), ([], ["a.rs"]))

    def test_equal_is_clean(self):
        self.assertEqual(judge({"a.rs": 1}, {"a.rs": 1}), ([], []))


class Repo(unittest.TestCase):
    def test_no_site_beyond_known(self):
        found = collections.Counter(f for f, _ in version_literals.scan_tree(ROOT))
        new, stale = judge(found, KNOWN)
        for f in stale:
            print("stale, remove me: %s" % f)
        self.assertEqual(new, [], "restated version literal: compare against the const")


if __name__ == "__main__":
    unittest.main()
