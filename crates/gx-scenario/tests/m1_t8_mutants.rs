//! The M1T-8 lane's mutants kill their scenarios at the fact the rule fixes
//! (CR 615.1, 615.2, 508.1b): `ShieldIgnoresSourceFilter` prevents a Spider's
//! combat damage it must deal, and `AttackingAnywhere` destroys a creature
//! that attacks another seat.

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
fn the_m1_t8_mutants_fail_at_the_fact_they_break() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let cases = [
        // The Spider's own combat damage is dealt, not prevented.
        (
            "ShieldIgnoresSourceFilter",
            "615/a-spell-prevents-combat-damage-from-non-spiders.scn",
            "Damage",
        ),
        // The Bear attacking the third seat is not attacking the caster.
        (
            "AttackingAnywhere",
            "508/attacking-you-is-the-seat-not-any-attacker.scn",
            "Zone",
        ),
    ];
    for (name, file, want) in cases {
        let path = root.join("scenarios").join(file);
        let clean = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::new());
        assert_eq!(clean.outcome, run::Outcome::Pass, "{file}");
        let m = mutation(name);
        let r = run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
        let msg = format!("{:?}", r.outcome);
        assert!(
            matches!(r.outcome, run::Outcome::Fail(_)),
            "{name} {file}: {msg}"
        );
        assert!(msg.contains(want), "{name} {file}: {msg}");
    }
}
