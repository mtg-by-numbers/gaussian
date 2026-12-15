// group: Deck117A + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::deck_117_a`: wrong engines for the cards of deck list 117,
//! first half (#5159). Each variant turns on a cold `gx_state::mutant::on` point in `gx-core`.
//! Compiled in a debug build only.

group! {
    Deck117A;
    /// A permanent put onto the battlefield "tapped" by a look or a search enters untapped
    /// (CR 701.20e, 110.2a).
    PutOntoBattlefieldUntapped,
    /// A Vehicle's crew ability resolving is never heard as "becomes crewed" (CR 702.122e).
    CrewedNotHeard,
    /// A creature that crews "as though its power were 2 greater" counts its own power only
    /// (CR 702.122a, 609.4).
    CrewBonusIgnored,
    /// A creature's rule to untap in each other player's untap step does nothing (CR 502.3).
    UntapOthersStepsIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PutOntoBattlefieldUntapped, "put-onto-battlefield-enters-untapped"),
    (M::CrewedNotHeard, "crewed-not-heard"),
    (M::CrewBonusIgnored, "crew-bonus-ignored"),
    (M::UntapOthersStepsIgnored, "untap-others-steps-ignored"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PutOntoBattlefieldUntapped,
        &["401.5"],
        &["a-real-look-at-the-top-puts-a-land-onto-the-battlefield-tapped"],
    ),
    (
        M::CrewedNotHeard,
        &["702.122e"],
        &["a-real-vehicle-becomes-crewed-when-its-crew-ability-resolves"],
    ),
    (
        M::CrewBonusIgnored,
        &["609.4"],
        &["a-real-pilot-token-crews-as-though-its-power-were-two-greater"],
    ),
    (
        M::UntapOthersStepsIgnored,
        &["502.3"],
        &["a-real-creature-untaps-its-controllers-creatures-in-each-other-players-untap-step"],
    ),
];

/// Where each wrong engine's branch lives.
pub const HOMES: &[(M, &str)] = &[
    (M::PutOntoBattlefieldUntapped, "gx-core::exec::library"),
    (M::CrewedNotHeard, "gx-core::exec::status"),
    (M::CrewBonusIgnored, "gx-core::control::activate::costs"),
    (M::UntapOthersStepsIgnored, "gx-core::control::step"),
];
