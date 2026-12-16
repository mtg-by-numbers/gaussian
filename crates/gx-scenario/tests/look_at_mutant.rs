//! The look-at-first-seat mutant kills each look scenario at the fact the rule fixes
//! (CR 701.20e): the looker alone comes to know the cards, so a wrong engine that shows them to
//! the owner of the hand or library (the active player, for the looker's own) instead leaves the real looker not knowing.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

#[test]
fn a_look_shown_to_the_first_seat_fails_each_look_scenario_at_what_is_known() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let m = Mutation::all()
        .map(|(m, _)| m)
        .find(|m| format!("{m:?}").contains("LookAtFirstSeat"))
        .expect("the mutant is registered");
    for file in [
        "701/a-real-own-top-look-shows-the-card-to-its-controller-only.scn",
        "701/a-real-hand-look-shows-the-hand-to-its-caster-only.scn",
        "701/a-real-target-library-look-shows-the-top-card-to-its-controller-only.scn",
    ] {
        let path = root.join("scenarios").join(file);
        let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
        let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        let msg = format!("{:?}", r.outcome);
        assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{file}: {msg}");
        assert!(msg.contains("known"), "{file}: {msg}");
    }
}
