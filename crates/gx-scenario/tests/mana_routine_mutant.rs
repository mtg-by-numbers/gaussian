//! The non-stack mana routine mutant kills the scenario at the fact the rule
//! fixes (CR 605.3b, 603.7): `NonStackManaRoutineOmitted` leaves `Exec` without
//! the mana ability's routine id when `stack_obj == 0`, so `DELAY` with
//! `delayed::PROGRAM` fails with `StepError::Exec(2)`.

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
fn nonstack_mana_routine_omitted_mutant_kills_mana_delayed_draw_scenario() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("mana_routine_mutant: no .cards/oracle-grammar; skipped");
        return;
    }
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let file = "605/a-real-mana-ability-schedules-a-delayed-upkeep-draw-trigger.scn";
    let path = root.join("scenarios").join(file);
    let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
    assert_eq!(
        clean.outcome,
        run::Outcome::Pass,
        "{file}: {:?}",
        clean.outcome
    );
    let m = mutation("NonStackManaRoutineOmitted");
    let (r, why) = run::run_file_traced(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert_eq!(
        why,
        Some(run::Failure::Expectation),
        "{file}: {:?}",
        r.outcome
    );
}
