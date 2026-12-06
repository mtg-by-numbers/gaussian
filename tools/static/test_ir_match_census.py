"""Tests for tools/static/ir_match_census.py (#2740)."""
import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import ir_match_census  # noqa: E402

EXHAUSTIVE = """
fn full(e: &Effect) -> u8 {
    match e {
        Effect::Draw => 1,
        Effect::Mill { n } => { *n }
    }
}
"""

WILDCARD = """
fn partial(e: &Effect) -> u8 {
    match e {
        Effect::Draw => 1,
        _ => 0,
    }
}
fn bound(c: &Cond) -> u8 {
    match c {
        Cond::Always => 1,
        other => other.id(),
    }
}
fn guarded(c: &Cond) -> u8 {
    match c {
        Cond::Always => 1,
        x if x.ok() => 2,
        Cond::Never => 3,
    }
}
"""

NOT_SITES = """
fn iflet(e: &Effect) -> bool {
    if let Effect::Draw = e { true } else { false }
}
fn macro_form(e: &Effect) -> bool {
    matches!(e, Effect::Draw)
}
// match e { Effect::Draw => 1, _ => 0 }
fn quoted() -> &'static str {
    let _ = "match e { Keyword::Flying => 1 }";
    let c = '{';
    match c { 'a' => "Prop::Tapped", _ => "x" }
}
fn other_enum(e: &SubEffect) -> u8 {
    match e { SubEffect::A => 1, MyEffect::B => 2 }
}
"""

NESTED = """
fn outer(k: &Keyword, e: &Effect) -> u8 {
    match k {
        Keyword::Flying => match e {
            Effect::Draw => 1,
            _ => 2,
        },
        Keyword::Haste => 3,
    }
}
"""


class Scan(unittest.TestCase):
    def test_exhaustive(self):
        self.assertEqual(ir_match_census.scan(EXHAUSTIVE)["Effect"], {"full": "exhaustive"})

    def test_wildcard_binding_and_guard(self):
        got = ir_match_census.scan(WILDCARD)
        self.assertEqual(got["Effect"], {"partial": "wildcard"})
        self.assertEqual(got["Cond"], {"bound": "wildcard", "guarded": "exhaustive"})

    def test_not_sites(self):
        got = ir_match_census.scan(NOT_SITES)
        self.assertEqual(got, {e: {} for e in ir_match_census.ENUMS})

    def test_nested_match_is_judged_alone(self):
        got = ir_match_census.scan(NESTED)
        self.assertEqual(got["Keyword"], {"outer": "exhaustive"})
        self.assertEqual(got["Effect"], {"outer": "wildcard"})


class Tree(unittest.TestCase):
    def test_fixture_crate(self):
        with tempfile.TemporaryDirectory() as d:
            src = os.path.join(d, "crates", "demo", "src")
            os.makedirs(src)
            with open(os.path.join(src, "a.rs"), "w") as f:
                f.write(EXHAUSTIVE + WILDCARD)
            with open(os.path.join(src, "b.rs"), "w") as f:
                f.write(NOT_SITES)
            summ = ir_match_census.summary(ir_match_census.census(d))
            self.assertEqual(
                summ["Effect"],
                {"files": 1, "functions": 2, "wildcard_functions": 1, "exhaustive_functions": 1},
            )
            self.assertEqual(summ["Cond"]["functions"], 2)
            self.assertEqual(summ["Prop"]["files"], 0)


if __name__ == "__main__":
    unittest.main()
