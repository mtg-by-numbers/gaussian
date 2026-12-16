// group: PreventionThen + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::prevention_then`: the engine points ([`POINTS`]) of a static prevention of
//! all the damage that is followed by gaining life, milling or exiling cards by
//! the amount prevented (issue 2726; CR 615.1, 615.5, 701.17a).

group! {
    PreventionThen;
    /// The damage is prevented and nothing follows it (wrong, CR 615.5).
    ThenDropped,
    /// What follows goes to the first seat, not the damaged player's
    /// controller (wrong, CR 615.5).
    ThenToFirstSeat,
    /// "Twice that many" cards read once (wrong, CR 615.5, 701.17a).
    MillOnce,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ThenDropped, "prevention-then-dropped"),
    (M::ThenToFirstSeat, "prevention-then-first-seat"),
    (M::MillOnce, "prevention-then-mill-once"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ThenDropped,
        &["615.5"],
        &[
            "a-real-prevention-of-noncombat-damage-to-you-gains-that-much-life",
            "a-real-prevention-of-damage-to-you-mills-twice-that-many-cards",
            "a-real-prevention-of-combat-damage-to-this-exiles-that-many-cards",
        ],
    ),
    (
        M::ThenToFirstSeat,
        &["615.5"],
        &["a-real-prevention-of-noncombat-damage-to-you-gains-that-much-life"],
    ),
    (
        M::MillOnce,
        &["701.17a"],
        &["a-real-prevention-of-damage-to-you-mills-twice-that-many-cards"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ThenDropped, "gx-core::replace"),
    (M::ThenToFirstSeat, "gx-core::replace"),
    (M::MillOnce, "gx-core::replace"),
];
