//! A fixture test for tools/static/bazel_test_data.py: it reads the ledger's repo
//! root, so `tests/one.rs` must be in the crate's `data`, which the fixture omits.

use gx_scenario::ledger;

#[test]
fn one_link_has_a_mutant() {
    let root = ledger::root().expect("repo root");
    let _ = ledger::inputs(&root).expect("ledger inputs");
}
