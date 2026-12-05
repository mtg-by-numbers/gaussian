//! `gx-scenario::run::engine::mutant::m1p_history`: the wrong engines of the
//! M1P-5c lane (this-turn history and whose-turn reads, CR 500.4, 603.2,
//! 603.4, 102.1, 102.2, 119.3). A variant is an engine point: a one-line
//! wrong branch behind `gx_state::mutant::on("name")` that `CoreEngine` turns
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points");
//! debug builds only.

use super::hooks::Hooks;

group! {
    M1pHistory;
    /// "A creature died this turn" counts only the creatures the
    /// controller owned, not every seat's (wrong, CR 700.4).
    DiedCountsOneSeat,
    /// "An opponent lost life this turn" reads the controller's own tally
    /// (wrong, CR 102.2).
    OpponentHistoryReadsController,
    /// "During an opponent's turn" always holds (wrong, CR 102.1).
    ActiveCondIgnored,
    /// "The first time during each of your turns" counts any turn's first
    /// gain (wrong, CR 102.1).
    YourTurnFlagIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DiedCountsOneSeat, "turn-history-one-seat"),
    (M::OpponentHistoryReadsController, "opponent-history-reads-controller"),
    (M::ActiveCondIgnored, "active-cond-ignored"),
    (M::YourTurnFlagIgnored, "your-turn-flag-ignored"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DiedCountsOneSeat,
        &["603.4"],
        &["morbid-reads-a-death-earlier-this-turn"],
    ),
    (
        M::OpponentHistoryReadsController,
        &["119.3"],
        &["an-opponent-who-lost-life-this-turn-satisfies-the-end-step-if"],
    ),
    (
        M::ActiveCondIgnored,
        &["102.1"],
        &["a-spell-cast-in-an-opponents-turn-triggers-the-watcher"],
    ),
    (
        M::YourTurnFlagIgnored,
        &["102.1"],
        &["the-first-life-gain-during-your-turn-only"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DiedCountsOneSeat, "gx-core::exec::tally::read"),
    (M::OpponentHistoryReadsController, "gx-core::trigger::cond::turn_history"),
    (M::ActiveCondIgnored, "gx-core::trigger::cond::holds"),
    (M::YourTurnFlagIgnored, "gx-core::trigger::cond::tally_nth"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
