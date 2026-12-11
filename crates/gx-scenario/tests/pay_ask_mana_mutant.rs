//! The pay-ask mana mutant kills the scenario at the fact the rule fixes
//! (CR 605.3a, 118.12): `PayAskNoMana` withholds ready mana abilities from a
//! `kind::PAY` ask, so `offered activate @quarry` fails.

gx_alloc::install!();

use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

fn mutation(name: &str) -> Mutation {
    Mutation::all()
        .map(|(m, _)| m)
        .chain(Mutation::scoped().map(|(m, _, _)| m))
        .find(|m| format!("{m:?}") == name)
        .unwrap_or_else(|| panic!("no mutation {name}"))
}

#[test]
fn pay_ask_no_mana_mutant_kills_mana_during_pay_ask_scenario() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("pay_ask_mana_mutant: no .cards/oracle-grammar; skipped");
        return;
    }
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "605/a-mana-ability-activates-during-a-resolving-payment-ask.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(
        clean.outcome,
        run::Outcome::Pass,
        "{file}: {:?}",
        clean.outcome
    );
    let m = mutation("PayAskNoMana");
    let (r, why) = run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert_eq!(
        why,
        Some(run::Failure::Expectation),
        "{file}: {:?}",
        r.outcome
    );
}
