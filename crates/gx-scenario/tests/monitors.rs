//! The rules monitors (`gx_core::control::monitor`) over scenario runs: each
//! row's clause is seen, through the hook, on a registered wrong engine that
//! breaks it at no expectation of the scenario; the real engine passes the same
//! scenarios and breaks none of them. The clauses no registered wrong engine
//! reaches are shown on a store broken from outside in `gx-core`'s
//! `tests/monitor_clauses.rs`. A debug build only: without debug assertions the
//! hook is compiled out (`LIVE`), and the test says so and checks that nothing
//! is found. No scenario here has a real card, so the test reads no card data.

gx_alloc::install!();

use gx_core::control::monitor::LIVE;
use gx_scenario::run::engine::Mutation;
use gx_scenario::run::monitors::{Finding, watched};
use gx_scenario::{ledger, run};

/// A wrong engine, a scenario it runs, and the invariant clause that sees it.
const KILLS: &[(&str, &str, &str, u8)] = &[
    (
        "CloakSimultaneous",
        "701/cloaking-twice-takes-two-cards-one-at-a-time.scn",
        "R-OFF-1",
        1,
    ),
    (
        "CastSourceReadsFaceDown",
        "406/a-face-down-exiled-card-is-checked-and-targeted-as-the-spell.scn",
        "R-OFF-4",
        3,
    ),
    (
        "ActivationNotOnStack",
        "701/activate-puts-the-ability-on-the-stack-and-pays.scn",
        "R-ZON-1c",
        1,
    ),
    (
        "ZeroToughnessStays",
        "704/zero-toughness-dies.scn",
        "R-SBA-1",
        1,
    ),
    (
        "LethalDamageUnread",
        "701/lethal-damage-destroys-a-creature.scn",
        "R-SBA-1",
        2,
    ),
    (
        "IllegalAuraEnters",
        "608/an-aura-with-an-illegal-target-goes-to-the-graveyard.scn",
        "R-SBA-1",
        4,
    ),
    (
        "TokenCreatedExiled",
        "111/a-treasure-token-sacrifices-for-mana.scn",
        "R-SBA-1",
        5,
    ),
    (
        "OpposedCountersStay",
        "704/counters-annihilate.scn",
        "R-SBA-1",
        6,
    ),
    (
        "ManaAbilityCheckDeferred",
        "117/a-mana-ability-is-followed-by-a-check.scn",
        "R-SBA-1",
        7,
    ),
    (
        "CommanderDamageNeeds22",
        "704/commander-damage-21-from-one-loses.scn",
        "R-SBA-1",
        10,
    ),
    (
        "LeaverKeepsObjects",
        "800/a-bare-leavers-aura-gives-the-creature-back.scn",
        "R-SBA-2",
        1,
    ),
    (
        "ControlRevertsToDeparted",
        "800/a-control-effect-ending-after-its-default-controller-left-exiles-it.scn",
        "R-SBA-2",
        2,
    ),
    (
        "ChoiceStaysWithLeaver",
        "800/a-choice-outlives-its-decider.scn",
        "R-SBA-2",
        3,
    ),
    (
        "ManaKeptAcrossSteps",
        "703/untap-and-cleanup-use-no-stack-and-no-priority.scn",
        "R-MAN-2",
        1,
    ),
    (
        "AttackTriggersAfterPriority",
        "508/an-attack-trigger-waits-for-the-declaration.scn",
        "R-TRG-2",
        1,
    ),
    (
        "LifelinkPerRecipient",
        "702/a-lifelink-source-dealing-damage-to-two-creatures-gains-once.scn",
        "R-TRG-1",
        1,
    ),
    (
        "EffectSetNotLocked",
        "611/more-keyword-grants-in-a-turn-than-locked-sets-all-apply.scn",
        "R-CAP-1",
        1,
    ),
    (
        "AbilityWithoutStack",
        "605/a-restricted-mana-ability-pays-while-its-condition-holds.scn",
        "R-CAP-1a",
        1,
    ),
    (
        "PoisonLosesAtEleven",
        "704/ten-poison-counters-lose.scn",
        "R-SBA-1",
        8,
    ),
    (
        "DrewEmptySeatSurvives",
        "704/drew-from-an-empty-library-loses.scn",
        "R-SBA-1",
        9,
    ),
    (
        "HoneOnEquipment",
        "122/hone-counters-pump-the-equipped-creature.scn",
        "R-DOM-1",
        6,
    ),
    (
        "NoncreatureEntersAttacking",
        "506/a-noncreature-put-onto-the-attack-never-attacks.scn",
        "R-CMB-1",
        1,
    ),
    (
        "ForeignCreatureEntersAttacking",
        "506/a-creature-under-another-seats-control-never-attacks.scn",
        "R-CMB-1",
        2,
    ),
];

/// The ids that only report: the real engine poses forced decisions the
/// partner contract asks for, two pending triggers may be equal by rule, an
/// approximate mana answer is a declared, counted limit, and the last two count
/// the priority checks a monitor could not make.
const REPORT: &[&str] = &["R-OFF-3", "R-TRG-1", "R-CAP-1a", "R-MON-1", "R-MON-2"];

/// The real engine on `file`, armed: it must pass, and a panic is the test's.
fn real(root: &std::path::Path, pin: &ledger::Pin, file: &str) -> Vec<Finding> {
    let path = root.join("scenarios").join(file);
    let run = || run::run_file(root, &path, pin, &mut run::CoreEngine::mutant(Mutation::None));
    let (result, found) = watched("real", file, run);
    assert!(
        matches!(result.outcome, run::Outcome::Pass),
        "{file}: the real engine does not pass: {:?}",
        result.outcome
    );
    found
}

/// Wrong engine `m` on `file`, armed.
fn wrong(root: &std::path::Path, pin: &ledger::Pin, file: &str, m: Mutation) -> Vec<Finding> {
    let path = root.join("scenarios").join(file);
    let name = m.to_string();
    // A wrong engine may panic: what it broke before that is not this test's.
    let run = || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run::run_file(root, &path, pin, &mut run::CoreEngine::mutant(m));
        }))
    };
    watched(&name, file, run).1
}

#[test]
fn each_row_sees_its_wrong_engine_and_the_real_engine_passes_and_breaks_none() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    for &(name, file, id, what) in KILLS {
        let real = real(&root, &inputs.pin, file);
        let blocking: Vec<&Finding> = real.iter().filter(|f| !REPORT.contains(&f.id)).collect();
        assert!(
            blocking.is_empty(),
            "{file}: the real engine breaks {blocking:?}"
        );
        let m = Mutation::by_name(name).unwrap_or_else(|| panic!("{name} is not registered"));
        let found = wrong(&root, &inputs.pin, file, m);
        if !LIVE {
            assert!(
                found.is_empty(),
                "{name}: the hook is compiled out, yet {found:?}"
            );
            continue;
        }
        let seen = |fs: &[Finding]| fs.iter().any(|f| f.id == id && f.what == what);
        assert!(
            seen(&found),
            "{name} on {file}: no {id}/{what} in {found:?}"
        );
        assert!(
            !seen(&real),
            "{file}: the real engine shows {id}/{what} too"
        );
    }
    if !LIVE {
        eprintln!("monitors: not live in this build (no debug assertions): nothing was checked");
    }
}

#[test]
fn a_run_that_is_not_armed_finds_nothing() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let m = Mutation::by_name("ZeroToughnessStays").expect("registered");
    let path = root.join("scenarios/704/zero-toughness-dies.scn");
    run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    let left = gx_state::mutant::monitor::take();
    assert!(
        left.iter().all(|b| b.count == 0),
        "an unarmed thread recorded a finding"
    );
}
