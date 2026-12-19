// group: DiscardInstead + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::discard_instead`: wrong engines of the
//! discard-instead replacement (`Repl::SelfDiscardedInstead`, CR 614.1a,
//! 701.9a, 113.6): a card an opponent's spell or ability makes its owner
//! discard goes onto the battlefield in place of the graveyard.

group! {
    DiscardInstead;
    /// The causer of the discard is not tested: your own discard effect, and the
    /// cleanup discard, put the card onto the battlefield too (wrong, CR 614.1a).
    DiscardInsteadAnyCauser,
    /// The redirect is not served: the discarded card goes to the graveyard
    /// whoever caused it (wrong, CR 614.1a).
    DiscardInsteadToGraveyard,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DiscardInsteadAnyCauser, "discard-instead-any-causer"),
    (M::DiscardInsteadToGraveyard, "discard-instead-to-graveyard"),
];

/// No mutation here is rule-wide: it applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DiscardInsteadAnyCauser,
        &["701.9a"],
        &["a-real-card-you-discard-yourself-goes-to-the-graveyard"],
    ),
    (
        M::DiscardInsteadToGraveyard,
        &["614.1a"],
        &["a-real-card-an-opponent-makes-you-discard-enters-the-battlefield"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DiscardInsteadAnyCauser, "gx-core::replace::filters::source_ok"),
    (M::DiscardInsteadToGraveyard, "gx-core::replace::filters::source_ok"),
];
