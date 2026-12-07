//! The restricted coloured mana's mutant kills the real-land scenario at the
//! fact the rule fixes (CR 106.6): the {R} for creature spells pays no instant.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

/// The mutation whose name is `name`, scoped or not.
fn mutation(name: &str) -> Mutation {
    Mutation::all()
        .map(|(m, _)| m)
        .chain(Mutation::scoped().map(|(m, _, _)| m))
        .find(|m| format!("{m:?}") == name)
        .unwrap_or_else(|| panic!("no mutation {name}"))
}

#[test]
fn the_coloured_mana_mutant_fails_the_creature_only_scenario() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "106/a-real-red-mana-pays-only-a-creature-spell.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    let m = mutation("ColouredManaPaysAnySpell");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert!(
        matches!(r.outcome, run::Outcome::Fail(_)),
        "{:?}",
        r.outcome
    );
    // Every rule-wide 106.6 mutant kills it too (the corpus mutation check).
    for (m, ids) in Mutation::all().filter(|(_, ids)| ids.contains(&"106.6")) {
        let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        assert!(
            matches!(r.outcome, run::Outcome::Fail(_)),
            "{m:?} {ids:?}: {:?}",
            r.outcome
        );
    }
}
