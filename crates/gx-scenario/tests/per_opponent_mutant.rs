//! The per-opponent word's mutant kills its scenario at the fact the rule
//! fixes (CR 115.1c, 601.2c): `PerOpponentSeatDropped` compiles the word with
//! no opponent test, so the controller's own creature is offered at the first
//! opponent's target.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

#[test]
fn the_seat_dropped_mutant_fails_at_the_offered_targets() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "601/a-real-saga-destroys-up-to-one-creature-of-each-opponent.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    let m = Mutation::scoped()
        .map(|(m, _, _)| m)
        .find(|m| format!("{m:?}") == "PerOpponentSeatDropped")
        .expect("PerOpponentSeatDropped");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert!(
        matches!(r.outcome, run::Outcome::Fail(_)),
        "{:?}",
        r.outcome
    );
    // Every rule-wide 601.2c mutant kills it too (the corpus mutation check).
    for (m, ids) in Mutation::all().filter(|(_, ids)| ids.contains(&"601.2c")) {
        let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        assert!(
            matches!(r.outcome, run::Outcome::Fail(_)),
            "{m:?} {ids:?}: {:?}",
            r.outcome
        );
    }
}
