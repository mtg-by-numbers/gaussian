//! `gx-scenario::run::engine::mutant::m1_l22`: the wrong engines of the
//! M1L-22 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1L22;
    /// "Can't be blocked by more than N creatures" is dropped from the card
    /// table, so any number of creatures may block (CR 509.1b).
    MaxBlockersIgnored,
    /// "If it had counters on it" is no test: the trigger fires for any
    /// permanent that leaves, counters or not (CR 603.10a, 603.4).
    HadCountersAlwaysTrue,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    // The other scenarios citing 509.1b test a rule bit, a filter or a
    // menace count, which a dropped limit leaves alone.
    M::MaxBlockersIgnored,
    &["509.1b"],
    &["cant-be-blocked-by-more-than-one"],
), (
    // The other scenarios citing 603.10a read a departed object's other
    // facts, which a dropped counters test leaves alone.
    M::HadCountersAlwaysTrue,
    &["603.10a", "603.4"],
    &["if-the-creature-that-left-had-counters"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}

#[cfg(test)]
mod tests {
    use crate::run::engine::Mutation;
    use crate::{ledger, run};

    /// The scenario a wrong engine must kill, and the `[expect]` line it dies
    /// on with its message.
    fn killed(name: &str, file: &str) -> (u32, String) {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name(name).unwrap_or_else(|| panic!("{name} not registered"));
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{name}: {bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("{name}: expected Fail, got {:?}", bad.outcome);
        };
        (ps[0].line, ps[0].msg.clone())
    }

    /// CR 509.1b, 702.111b: with the limit dropped, the 4-power menace
    /// attacker is offered its one blocker (the first line to expect none).
    #[test]
    fn a_dropped_limit_offers_a_menace_attacker_its_one_blocker() {
        assert_eq!(
            killed("MaxBlockersIgnored", "509/cant-be-blocked-by-more-than-one.scn").0,
            51
        );
    }

    /// CR 603.10a, 603.4: with no test the first creature to die, which had
    /// no counters, triggers the ability (the first line to expect none).
    #[test]
    fn a_dropped_test_triggers_for_a_creature_without_counters() {
        assert_eq!(
            killed("HadCountersAlwaysTrue", "603/if-the-creature-that-left-had-counters.scn").0,
            37
        );
    }
}
