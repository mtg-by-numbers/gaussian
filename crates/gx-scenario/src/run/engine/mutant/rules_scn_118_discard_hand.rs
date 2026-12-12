// group: Rules118DiscardHand + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::rules_scn_118_discard_hand`: the wrong
//! engine for "discard your hand" as a cost (CR 118.3, 701.9a): an empty hand
//! cannot pay it, or only one card of the hand is discarded.

group! {
    Rules118DiscardHand;
    /// An empty hand cannot pay a discard-hand cost (wrong, CR 118.3: the
    /// cost asks only for what it names).
    DiscardHandNeedsACard,
    /// A discard-hand cost discards one card of the hand (wrong, CR 701.9a).
    DiscardHandTakesOne,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DiscardHandNeedsACard, "discard-hand-needs-a-card"),
    (M::DiscardHandTakesOne, "discard-hand-takes-one"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DiscardHandNeedsACard,
        &["118.3"],
        &["a-discard-hand-cost-is-paid-with-an-empty-hand"],
    ),
    (
        M::DiscardHandTakesOne,
        &["701.9"],
        &["a-discard-hand-cost-discards-every-card-at-once"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DiscardHandNeedsACard, "gx-core::control::activate"),
    (M::DiscardHandTakesOne, "gx-core::control::activate"),
];
