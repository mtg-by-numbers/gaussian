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
    /// A spectacle cost's "an opponent lost life this turn" reads the
    /// caster's own tally (wrong, CR 702.137a, 102.2).
    SpectacleHistoryReadsController,
    /// "During an opponent's turn" always holds (wrong, CR 102.1).
    ActiveCondIgnored,
    /// "The first time during each of your turns" counts any turn's first
    /// gain (wrong, CR 102.1).
    YourTurnFlagIgnored,
    /// An intervening "if A or B" holds only when both members do (wrong,
    /// CR 603.4).
    CompoundOrNeedsBoth,
    /// An intervening "if A and B" holds when either member does (wrong,
    /// CR 603.4).
    CompoundAndNeedsEither,
    /// An intervening "if it wasn't kicked" tests the kick itself (wrong,
    /// CR 603.4, 702.33a).
    NotKickedTestsKicked,
    /// An intervening "if that player controls more than you" counts the
    /// event's seat as the controller, so the two counts are the same (wrong,
    /// CR 603.4, 603.2).
    CountVsReadsController,
    /// An intervening "if defending player controls more than you" counts the
    /// defending seat as the controller, so the two counts are the same
    /// (wrong, CR 603.4, 506.2).
    CountVsDefendingReadsController,
    /// An intervening "if the number of attackers is greater than the number
    /// of counters on it" reads the source as holding none (wrong, CR 603.4,
    /// 122.1).
    CountVsCountersReadsNone,
    /// Dethrone's "the player with the most life or tied" holds only for a
    /// strictly greatest life total, so a tie fails (wrong, CR 702.105a).
    DethroneNeedsStrictlyMost,
    /// "Attacks the player with the most life" reads the defending player of
    /// the combatant (which includes a planeswalker's controller) instead of
    /// requiring the creature to attack a player (wrong, CR 702.105a, 508.1b).
    MostLifeReadsDefendingPlayer,
    /// "Attacks a player who controls N or more of X" reads the defending
    /// player (including a planeswalker's controller) instead of requiring an
    /// attack on a player (wrong, CR 508.3a, 508.1b).
    DefenderCountHearsPlaneswalker,
    /// "Attacks a player who controls N or more of X" counts the controller's
    /// objects instead of the attacked player's (wrong, CR 508.3a, 506.2).
    DefenderCountReadsController,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DiedCountsOneSeat, "turn-history-one-seat"),
    (M::OpponentHistoryReadsController, "opponent-history-reads-controller"),
    (M::SpectacleHistoryReadsController, "spectacle-history-reads-controller"),
    (M::ActiveCondIgnored, "active-cond-ignored"),
    (M::YourTurnFlagIgnored, "your-turn-flag-ignored"),
    (M::CompoundOrNeedsBoth, "compound-or-needs-both"),
    (M::CompoundAndNeedsEither, "compound-and-needs-either"),
    (M::NotKickedTestsKicked, "not-kicked-tests-kicked"),
    (M::CountVsReadsController, "count-vs-reads-controller"),
    (
        M::CountVsDefendingReadsController,
        "count-vs-defending-reads-controller",
    ),
    (M::CountVsCountersReadsNone, "count-vs-counters-reads-none"),
    (M::DethroneNeedsStrictlyMost, "dethrone-needs-strictly-most"),
    (
        M::MostLifeReadsDefendingPlayer,
        "most-life-reads-defending-player",
    ),
    (
        M::DefenderCountHearsPlaneswalker,
        "defender-count-hears-planeswalker",
    ),
    (
        M::DefenderCountReadsController,
        "defender-count-reads-controller",
    ),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DiedCountsOneSeat,
        &["603.4"],
        &[
            "morbid-reads-a-death-earlier-this-turn",
            "a-death-under-any-control-counts-for-every-seat-this-turn",
        ],
    ),
    (
        M::OpponentHistoryReadsController,
        &["119.3", "603.4"],
        &[
            "an-opponent-who-lost-life-this-turn-satisfies-the-end-step-if",
            "an-entry-under-an-opponents-control-satisfies-the-enters-if",
        ],
    ),
    (
        M::SpectacleHistoryReadsController,
        &["702.137a"],
        &["a-real-spectacle-spell-is-offered-only-after-an-opponent-loses-life"],
    ),
    (
        M::ActiveCondIgnored,
        &["102.1"],
        &[
            "a-spell-cast-in-an-opponents-turn-triggers-the-watcher",
            "an-off-turn-cast-trigger-checks-the-casters-turn",
        ],
    ),
    (
        M::YourTurnFlagIgnored,
        &["102.1"],
        &["the-first-life-gain-during-your-turn-only"],
    ),
    (
        M::CompoundOrNeedsBoth,
        &["603.4"],
        &["an-or-condition-holds-when-either-member-does"],
    ),
    (
        M::CompoundAndNeedsEither,
        &["603.4"],
        &["an-and-condition-needs-both-members"],
    ),
    (
        M::NotKickedTestsKicked,
        &["603.4"],
        &["a-not-kicked-condition-spares-a-kicked-permanent"],
    ),
    (
        M::CountVsReadsController,
        &["603.4"],
        &["a-count-versus-condition-compares-the-event-players-count-with-yours"],
    ),
    (
        M::CountVsDefendingReadsController,
        &["603.4"],
        &["a-defending-players-count-versus-yours-condition-compares-their-lands-with-yours"],
    ),
    (
        M::CountVsCountersReadsNone,
        &["603.4"],
        &["a-count-versus-counters-condition-false-at-the-event-does-not-trigger"],
    ),
    (
        M::DethroneNeedsStrictlyMost,
        &["702.105a"],
        &["dethrone-counts-a-tie-for-the-most-life"],
    ),
    (
        M::MostLifeReadsDefendingPlayer,
        &["702.105a"],
        &["dethrone-attacking-a-planeswalker-adds-no-counter"],
    ),
    (
        M::DefenderCountHearsPlaneswalker,
        &["508.3a", "508.1b"],
        &["attacking-a-planeswalker-whose-controller-has-eight-lands-does-not-trigger"],
    ),
    (
        M::DefenderCountReadsController,
        &["508.3a", "508.1b"],
        &[
            "attacking-a-player-with-eight-lands-triggers",
            "attacking-a-player-with-seven-lands-does-not-trigger",
            "two-attackers-at-two-players-trigger-only-for-eight-lands",
        ],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DiedCountsOneSeat, "gx-core::exec::tally::read"),
    (M::OpponentHistoryReadsController, "gx-core::trigger::cond::turn_history"),
    (M::SpectacleHistoryReadsController, "gx-core::control::cast::affinity::tally_holds"),
    (M::ActiveCondIgnored, "gx-core::trigger::cond::holds"),
    (M::YourTurnFlagIgnored, "gx-core::trigger::cond::tally_nth"),
    (M::CompoundOrNeedsBoth, "gx-core::trigger::program"),
    (M::CompoundAndNeedsEither, "gx-core::trigger::program"),
    (M::NotKickedTestsKicked, "gx-core::trigger::cond::holds"),
    (M::CountVsReadsController, "gx-core::trigger::cond::holds"),
    (M::CountVsDefendingReadsController, "gx-core::trigger::cond::holds"),
    (M::CountVsCountersReadsNone, "gx-core::trigger::cond::holds"),
    (M::DethroneNeedsStrictlyMost, "gx-core::trigger::cond::compare"),
    (
        M::MostLifeReadsDefendingPlayer,
        "gx-core::trigger::cond::compare",
    ),
    (
        M::DefenderCountHearsPlaneswalker,
        "gx-core::trigger::cond::compare",
    ),
    (
        M::DefenderCountReadsController,
        "gx-core::trigger::cond::compare",
    ),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
