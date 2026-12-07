//! The M1T-5 lane's mutant kills its scenario at the fact the rule fixes
//! (CR 601.2d, 120.2): `DividedSharesSwapped` reads each target's share from
//! its neighbour, so the 2 and the 1 of the divided damage land swapped.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

#[test]
fn the_divided_shares_mutant_fails_at_the_life_totals() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "601/a-real-divided-damage-gives-each-target-its-share.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    let m = Mutation::scoped()
        .map(|(m, _, _)| m)
        .find(|m| format!("{m:?}") == "DividedSharesSwapped")
        .expect("DividedSharesSwapped");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert!(
        matches!(r.outcome, run::Outcome::Fail(_)),
        "{:?}",
        r.outcome
    );
    // The rule-wide 601.2d mutant kills it too (the corpus mutation check).
    let m = Mutation::all()
        .map(|(m, _)| m)
        .find(|m| format!("{m:?}") == "ShareShifted")
        .expect("ShareShifted");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert!(
        matches!(r.outcome, run::Outcome::Fail(_)),
        "ShareShifted: {:?}",
        r.outcome
    );
}
