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
    /// Damage dealt to the defending player is looked for at the player whose turn it is (CR 508.5).
    DamagedIsActive,
    /// A general intervening "if" that names the defending player asks the ability's controller (CR 508.5).
    TestedIsController,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReadsController, "defending-condition-reads-controller"),
    (M::TieIsNotMost, "defending-most-needs-no-tie"),
    (M::DamagedIsActive, "damaged-defender-is-the-active-player"),
    (M::TestedIsController, "tested-defender-is-the-controller"),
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
        M::ReadsController,
        &["508.5"],
        &["a-real-attacker-grows-when-its-defending-player-is-poisoned"],
    ),
    (
        M::TestedIsController,
        &["508.5"],
        &[
            "a-real-attacker-flies-over-a-player-with-two-cards-in-hand",
            "a-real-thief-exiles-the-top-card-of-the-defending-player-with-the-larger-hand",
        ],
    ),
    (
        M::DamagedIsActive,
        &["508.5"],
        &[
            "a-real-aura-destroys-an-artifact-of-the-defending-player-its-creature-damaged",
            "a-real-beast-that-damages-its-defending-player-damages-each-blocking-creature",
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
    (M::DamagedIsActive, "gx-core::trigger::cond::compare"),
    (M::TestedIsController, "gx-core::trigger::cond::tested"),
];
