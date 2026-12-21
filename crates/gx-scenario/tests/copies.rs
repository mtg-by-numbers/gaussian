//! The position-copy checks (`gx_scenario::run::copies`) over scenario runs:
//! each row's finding is seen on a registered wrong engine, on a copy of a
//! decision its scenario reaches, whatever answer the scenario itself gives;
//! the real engine passes the same scenarios and its copies show nothing. One
//! row for each kind of finding and each decision topic a registered wrong
//! engine reaches on a scenario without real cards, so the test reads no card
//! data. The two answers `apply` must refuse (another decision's tag, an index
//! past the list) have no wrong engine: no engine point sits in `apply`'s
//! checks; `gx-bench`'s `offers_complete` test shows their verdict alone. Nor
//! has a listing that writes (`WRITE`) or moves the decision's tag (`TAG`):
//! the second is seen on the real engine's seeded boards (`offers --boards
//! --answers`).

gx_alloc::install!();

use gx_scenario::run::copies::{Finding, Tally, watched};
use gx_scenario::run::engine::Mutation;
use gx_scenario::{ledger, run};

/// A wrong engine, a scenario it runs, the invariant and the start of what a copy shows.
const KILLS: &[(&str, &str, &str, &str)] = &[
    (
        "ProtectorMayAttack",
        "310/the-protector-cannot-attack-its-battle.scn",
        "R-OFF-1",
        "ERROR DeclareAttackers/Plain",
    ),
    (
        "PickDoneEarly",
        "701/a-search-for-a-quantity-must-find.scn",
        "R-OFF-1",
        "ERROR Choose/Library",
    ),
    (
        "SelfTargetOffered",
        "115/a-spell-is-not-its-own-target.scn",
        "R-OFF-1",
        "ERROR Choose/Target",
    ),
    (
        "AnnounceXUnfiltered",
        "601/an-x-target-spell-offers-only-x-with-a-target.scn",
        "R-OFF-1",
        "ERROR Choose/Announce",
    ),
    (
        "ConvokePerObject",
        "702/convoke-taps-creatures-to-pay.scn",
        "R-OFF-1",
        "ERROR Choose/Mana",
    ),
    (
        "PickDoneEarly",
        "702/delve-exiles-graveyard-cards-to-pay.scn",
        "R-OFF-1",
        "ERROR Choose/Permanent",
    ),
    (
        "ReselectOffersAttackingSeat",
        "508/a-reselect-cannot-name-the-controller-or-a-defender-out-of-range.scn",
        "R-OFF-1",
        "ERROR Choose/Plain",
    ),
    (
        "CloakSimultaneous",
        "701/cloaking-twice-takes-two-cards-one-at-a-time.scn",
        "R-OFF-1",
        "ERROR Priority/Plain",
    ),
    (
        "EffectSetNotLocked",
        "611/more-keyword-grants-in-a-turn-than-locked-sets-all-apply.scn",
        "R-OFF-1",
        "STALL Priority/Plain",
    ),
    (
        "UnpayableCastableWithAdditional",
        "118/an-alternative-cost-casts-a-card-with-no-mana-cost.scn",
        "R-OFF-5",
        "NOOP Priority/Plain class0x30",
    ),
    (
        "CantLoseCostPayable",
        "614/a-cost-that-includes-an-event-that-cant-happen-cannot-be-paid.scn",
        "R-OFF-5",
        "NOOP Priority/Plain class0x40",
    ),
    (
        "AttackNoManaWindow",
        "106/mana-barred-from-nonartifact-spells-pays-an-attack-tax.scn",
        "R-OFF-5",
        "NOOP DeclareAttackers/Plain",
    ),
    (
        "SicknessIgnored",
        "107/a-creature-taken-this-turn-cannot-pay-tap.scn",
        "R-CH-1",
        "LIST Priority/Plain",
    ),
    (
        "TapLegSkipsTap",
        "602/tap-three-untapped-permanents-as-a-cost.scn",
        "R-CH-1",
        "LIST Choose/Permanent",
    ),
];

/// The real engine on `file`, its copies watched: it must pass, and a panic is the test's.
fn real(root: &std::path::Path, pin: &ledger::Pin, file: &str) -> (Vec<Finding>, Tally) {
    let path = root.join("scenarios").join(file);
    let run = || run::run_file(root, &path, pin, &mut run::CoreEngine::mutant(Mutation::None));
    let (result, found, tally) = watched("real", file, run);
    assert!(
        matches!(result.outcome, run::Outcome::Pass),
        "{file}: the real engine does not pass: {:?}",
        result.outcome
    );
    (found, tally)
}

/// Wrong engine `m` on `file`, its copies watched.
fn wrong(root: &std::path::Path, pin: &ledger::Pin, file: &str, m: Mutation) -> Vec<Finding> {
    let path = root.join("scenarios").join(file);
    let name = m.to_string();
    // A wrong engine may panic: what its copies showed before that is kept.
    let run = || {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run::run_file(root, &path, pin, &mut run::CoreEngine::mutant(m));
        }))
    };
    watched(&name, file, run).1
}

#[test]
fn each_row_sees_its_wrong_engine_on_a_copy_and_the_real_engine_shows_nothing() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    for &(name, file, id, what) in KILLS {
        let (real, tally) = real(&root, &inputs.pin, file);
        assert!(real.is_empty(), "{file}: the real engine's copies show {real:?}");
        assert!(
            tally.decisions > 0 && tally.applied == tally.listed && tally.cut == 0,
            "{file}: every listed answer of every decision was applied: {tally:?}"
        );
        let m = Mutation::by_name(name).unwrap_or_else(|| panic!("{name} is not registered"));
        let found = wrong(&root, &inputs.pin, file, m);
        if !gx_state::mutant::LIVE {
            // Without debug assertions a wrong engine is the real one.
            assert!(found.is_empty(), "{name}: no engine point is live, yet {found:?}");
            continue;
        }
        assert!(
            found.iter().any(|f| f.id == id && f.what.starts_with(what)),
            "{name} on {file}: no {id} `{what}` in {found:?}"
        );
    }
}

#[test]
fn a_run_that_is_not_watched_copies_nothing() {
    let root = ledger::root().expect("repo root");
    let inputs = ledger::inputs(&root).expect("ledger inputs");
    let m = Mutation::by_name("ProtectorMayAttack").expect("registered");
    let path = root.join("scenarios/310/the-protector-cannot-attack-its-battle.scn");
    run::run_file(&root, &path, &inputs.pin, &mut run::CoreEngine::mutant(m));
    assert!(gx_scenario::run::copies::found().is_empty());
    assert!(gx_scenario::run::copies::tallies().is_empty());
}
