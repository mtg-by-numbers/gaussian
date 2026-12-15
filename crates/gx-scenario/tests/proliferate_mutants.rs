//! Proliferate's mutants kill the one-choice scenario at the fact the rule
//! fixes (CR 701.34a): each chosen permanent and player gets one counter of
//! each kind it has, and nothing unchosen changes.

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
fn the_proliferate_mutants_fail_the_one_choice_scenario() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "701/proliferate-chooses-any-number-at-once.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    for name in [
        // The chosen player's poison stays at 4.
        "ProliferateSkipsPlayers",
        // The permanent with two kinds gets only the first.
        "ProliferateOnlyOneKind",
        // The unchosen permanent grows too.
        "ProliferateUnchosenToo",
    ] {
        let m = mutation(name);
        let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        assert!(
            matches!(r.outcome, run::Outcome::Fail(_)),
            "{name}: {:?}",
            r.outcome
        );
    }
}

#[test]
fn the_listed_kinds_wrong_compile_fails_the_real_card_scenario() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "122/proliferate-adds-every-kind-the-permanent-holds.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    let m = mutation("ProliferateListedKindsOnly");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{:?}", r.outcome);
}

#[test]
fn a_forced_pay_or_lose_fails_the_real_card_scenario() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "118/pay-or-lose-the-game-may-be-declined.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    let m = mutation("PayIfYouDontForced");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{:?}", r.outcome);
}

#[test]
fn a_declinable_required_return_fails_the_real_card_scenario() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "118/a-real-required-return-is-made-with-no-question.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
    // The energy payment of the same rule is made with no question too.
    let other = "118/a-real-required-energy-payment-that-cannot-be-made-returns-the-creature.scn";
    let energy = root.join("scenarios").join(other);
    let clean = run::run_file(&root, &energy, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(clean.outcome, run::Outcome::Pass, "{other}");
    let m = mutation("MustPaymentDeclined");
    let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert!(matches!(r.outcome, run::Outcome::Fail(_)), "{:?}", r.outcome);
}
