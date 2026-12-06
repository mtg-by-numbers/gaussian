"""Tests for tools/static/version_literals.py (#2741)."""
import collections
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import version_literals  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

# Sites a pending PR removes: file -> number of restated literals. The real-tree
# test fails on a site outside this list or a count above its entry. An entry
# with fewer sites, or none, only prints `stale, remove me` (one-sided, like the
# ratchet), so a PR that removes sites may land first. It only shrinks.
KNOWN = {
    # PR #2785 compares these against the const.
    "crates/gx-front/tests/alternative_cost.rs": 1,
    "crates/gx-front/tests/attacks_defender.rs": 1,
    "crates/gx-front/tests/combat_tax.rs": 1,
    "crates/gx-front/tests/commander_state.rs": 1,
    "crates/gx-front/tests/counter_spell.rs": 2,
    "crates/gx-front/tests/entry_grant.rs": 1,
    "crates/gx-front/tests/must_attack.rs": 1,
    "crates/gx-front/tests/player_rule.rs": 1,
    "crates/gx-front/tests/rule_untap.rs": 1,
    "crates/gx-front/tests/sacrifice_effect.rs": 2,
    "crates/gx-front/tests/w10_anyof.rs": 1,
    "crates/gx-front/tests/w10_cmdr.rs": 1,
    "crates/gx-front/tests/w10_costred.rs": 1,
    "crates/gx-front/tests/w10_enter.rs": 1,
    "crates/gx-front/tests/w10_flow.rs": 1,
    "crates/gx-front/tests/w10_library.rs": 1,
    "crates/gx-front/tests/w10_modal.rs": 1,
    "crates/gx-front/tests/w11_casting.rs": 1,
    "crates/gx-front/tests/w11_cda.rs": 1,
    "crates/gx-front/tests/w11_cycling.rs": 2,
    "crates/gx-front/tests/w11_discard.rs": 2,
    "crates/gx-front/tests/w11_dmgtrig.rs": 2,
    "crates/gx-front/tests/w11_mana.rs": 2,
    "crates/gx-front/tests/w11_pay.rs": 2,
    "crates/gx-front/tests/w11_players.rs": 2,
    "crates/gx-front/tests/w11_rule.rs": 2,
    # PR #2654 touches these two; its follow-up removes them.
    "crates/gx-front/tests/identity_life.rs": 1,
    "crates/gx-front/tests/w10_arith.rs": 1,
}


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
