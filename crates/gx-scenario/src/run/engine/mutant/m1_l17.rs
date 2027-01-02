//! `gx-scenario::run::engine::mutant::m1_l17`: the wrong engines of the
//! M1L-17 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1L17;
    /// "If an opponent has more ...", "if you control the object with the
    /// highest ..." never holds when the event occurs: the trigger never
    /// goes on the stack (CR 603.4).
    VersusNeverHolds,
    /// "If an opponent controls more creatures than you" reads the
    /// controller's own count alone, so any creature of theirs beats nothing
    /// and none of their own beats nothing (CR 603.4).
    OppCountReadsController,
    /// "The highest mana value" is taken among the controller's own objects
    /// only, so controlling any one of them is controlling the highest
    /// (CR 603.4, 202.3).
    HighestOnlyYours,
    /// "Activate only if your life total is at least N greater than your
    /// starting life total" is no restriction (CR 602.5, 119.1).
    LifeGateIgnored,
    /// `GET` of `prop::MONARCH` reads 0 for every seat, so no controller is
    /// the monarch (CR 726.2).
    MonarchReadZero,
    /// `GET` of `prop::MONARCH` reads 1 for every seat once any seat holds the
    /// crown (CR 608.2h).
    MonarchReadAnySeat,
    /// `GET` of `prop::MONARCH` reads 1 for every seat when nobody holds the
    /// crown (CR 608.2h).
    MonarchReadTrueWithNone,
    /// "At the beginning of your upkeep, if you're the monarch" is not tested
    /// when the step begins: the row's `cond::MONARCH` always holds, so the
    /// ability triggers for a controller who is not the monarch (CR 603.4).
    MonarchTriggerCondIgnored,
    /// "If there is no monarch" and "if an opponent is the monarch" ask the controller alone
    /// (CR 603.4).
    MonarchTriggerCondReadsYou,
    /// "If you have the initiative" asks who the monarch is, as the event occurs and as the
    /// ability resolves (CR 727.2).
    DesignationReadAsMonarch,
    /// Of "the creature with the greatest power among its player's" that dies, any one that dies
    /// is that creature (CR 603.10a).
    GreatestMovedIsAny,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::MonarchReadZero, "monarch-read-zero"),
    (M::MonarchReadAnySeat, "monarch-read-any-seat"),
    (M::MonarchReadTrueWithNone, "monarch-read-true-with-none"),
    (M::MonarchTriggerCondIgnored, "monarch-trigger-cond-ignored"),
    (
        M::MonarchTriggerCondReadsYou,
        "monarch-trigger-cond-reads-you",
    ),
    (M::DesignationReadAsMonarch, "designation-read-as-monarch"),
    (M::GreatestMovedIsAny, "greatest-moved-is-any"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::VersusNeverHolds,
        &["603.4"],
        &[
            "if-an-opponent-has-more-life",
            "if-you-control-the-highest-mana-value-artifact",
        ],
    ),
    (
        M::OppCountReadsController,
        &["603.4"],
        &["if-an-opponent-has-more-life"],
    ),
    (
        M::HighestOnlyYours,
        &["603.4"],
        &["if-you-control-the-highest-mana-value-artifact"],
    ),
    (
        M::LifeGateIgnored,
        &["602.5"],
        &["life-seven-above-starting"],
    ),
    (
        M::MonarchReadZero,
        &["726.2"],
        &["the-monarch-gets-the-angel-at-its-upkeep"],
    ),
    (
        M::MonarchReadAnySeat,
        &["608.2h"],
        &["another-seat-being-the-monarch-gets-the-spirit"],
    ),
    (
        M::MonarchReadTrueWithNone,
        &["608.2h"],
        &["with-no-monarch-the-upkeep-makes-the-spirit"],
    ),
    (
        M::MonarchTriggerCondIgnored,
        &["603.4"],
        &["an-upkeep-trigger-without-the-monarchy-does-not-trigger"],
    ),
    (
        M::MonarchTriggerCondReadsYou,
        &["603.2b"],
        &["a-real-upkeep-asks-whether-an-opponent-is-the-monarch"],
    ),
    (
        M::DesignationReadAsMonarch,
        &["727.1"],
        &["a-real-end-step-asks-whether-its-controller-has-the-initiative"],
    ),
    (
        M::GreatestMovedIsAny,
        &["603.10a"],
        &["a-real-hunter-counts-who-dies-with-the-greatest-power-of-its-player"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::MonarchReadZero, "gx-core::exec::each"),
    (M::MonarchReadAnySeat, "gx-core::exec::each"),
    (M::MonarchReadTrueWithNone, "gx-core::exec::each"),
    (M::MonarchTriggerCondIgnored, "gx-core::trigger::cond"),
    (M::MonarchTriggerCondReadsYou, "gx-core::trigger::cond"),
    (M::DesignationReadAsMonarch, "gx-core::trigger::cond"),
    (M::GreatestMovedIsAny, "gx-core::trigger::cond"),
];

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

    const LIFE: &str = "603/if-an-opponent-has-more-life.scn";
    const HIGHEST: &str = "603/if-you-control-the-highest-mana-value-artifact.scn";
    const START: &str = "602/life-seven-above-starting.scn";

    /// CR 603.4: with no test when the event occurs every creature triggers,
    /// level life and a tied count included (the first lines to expect none).
    #[test]
    fn a_condition_dropped_when_the_event_occurs_triggers_a_level_game() {
        let lines = [LIFE, HIGHEST].map(|f| killed("InterveningOnResolveOnly", f).0);
        assert_eq!(lines, [41, 57]);
    }

    /// CR 603.4: a condition that never holds leaves the first real trigger
    /// off the stack.
    #[test]
    fn a_condition_that_never_holds_never_triggers() {
        let lines = [LIFE, HIGHEST].map(|f| killed("VersusNeverHolds", f).0);
        assert_eq!(lines, [50, 36]);
    }

    /// CR 603.4: reading only the controller's own count, a tied game still
    /// triggers.
    #[test]
    fn the_controllers_own_count_triggers_a_tie() {
        assert_eq!(killed("OppCountReadsController", LIFE).0, 107);
    }

    /// CR 603.4, 202.3: the highest among the controller's own objects is
    /// always the controller's.
    #[test]
    fn the_highest_among_ones_own_triggers_while_another_seat_has_more() {
        assert_eq!(killed("HighestOnlyYours", HIGHEST).0, 57);
    }

    /// CR 602.5: with no restriction the ability is offered at six over the
    /// start.
    #[test]
    fn an_unrestricted_activation_is_offered_below_the_margin() {
        assert_eq!(killed("LifeGateIgnored", START).0, 34);
    }
}
