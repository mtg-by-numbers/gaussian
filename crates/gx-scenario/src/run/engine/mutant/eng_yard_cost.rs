// group: EngYardCost + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_yard_cost`: wrong engines for a card
//! cast from its owner's graveyard for a cost of its own (CR 601.3, 118.9).
//! The variant turns on a compile toggle that breaks half of what the id says.

group! {
    EngYardCost;
    /// The compiled permission drops the cost's sacrifice leg, so nothing is
    /// sacrificed (CR 118.9, 601.2h).
    LegDropped,
}

/// No variant here turns on an engine point.
pub const POINTS: &[(M, &str)] = &[];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::LegDropped => Some("yard-cost-leg-dropped"),
    }
}

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LegDropped,
        &["118.3"],
        &["a-real-creature-casts-from-the-graveyard-sacrificing-two-creatures"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LegDropped, "gx-compile::casting::yard"),
];
