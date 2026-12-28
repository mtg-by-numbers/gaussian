// group: DefendingState + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::defending_state`: wrong answers to a combat rule that asks
//! what the defending player has, counters or the most permanents of a kind (CR 122.1, 506.2,
//! 508.5): engine points.

group! {
    DefendingState;
    /// The creature's own controller is asked (CR 506.2).
    ReadsController,
    /// A tie for the most is not enough.
    TieIsNotMost,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReadsController, "defending-condition-reads-controller"),
    (M::TieIsNotMost, "defending-most-needs-no-tie"),
];

/// No variant is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped variants: CR ids and the scenario file stems each must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ReadsController,
        &["509.1b"],
        &[
            "a-real-creature-is-unblockable-by-a-player-with-a-rad-counter",
            "a-real-creature-is-unblockable-by-a-player-with-the-most-creatures",
        ],
    ),
    (
        M::TieIsNotMost,
        &["509.1b"],
        &["a-real-creature-is-unblockable-by-a-player-with-the-most-creatures"],
    ),
];

/// The module each variant breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ReadsController, "gx-core::trigger::cond::compare"),
    (M::TieIsNotMost, "gx-core::trigger::cond::compare"),
];
