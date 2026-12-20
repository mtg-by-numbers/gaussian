// group: ConditionAfterMove + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::condition_after_move`: the wrong engines
//! of a cast whose payment needs a mana ability with an activation condition
//! that the card's move to the stack changes (CR 601.2a, 601.2g, 602.5b): from
//! the graveyard and from a hand (`gx_core::control::cast::list_help::hold`,
//! #6479, #6492).

group! {
    ConditionAfterMove;
    /// The listing reads every activation condition of the caster's mana
    /// abilities with the card cast still in the graveyard, so a cast whose
    /// payment needs a mana ability the card's move to the stack turns off is
    /// listed (wrong, CR 601.2a, 602.5b).
    ListingReadsConditionInYard,
    /// The listing reads every activation condition of the caster's mana
    /// abilities with the card cast still in the hand, so a cast whose payment
    /// needs a mana ability the card's move to the stack turns off is listed
    /// (wrong, CR 601.2a, 601.2g).
    ListingReadsConditionInHand,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::ListingReadsConditionInYard,
        "listing-reads-condition-in-yard",
    ),
    (
        M::ListingReadsConditionInHand,
        "listing-reads-condition-in-hand",
    ),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ListingReadsConditionInYard,
        &["601.2g"],
        &["a-real-escape-cast-is-listed-for-the-mana-it-has-with-the-card-on-the-stack"],
    ),
    (
        M::ListingReadsConditionInHand,
        &["601.2g"],
        &["a-real-hand-cast-is-listed-for-the-mana-it-has-with-the-card-on-the-stack"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::ListingReadsConditionInYard,
        "gx-core::control::cast::list_help::hold",
    ),
    (
        M::ListingReadsConditionInHand,
        "gx-core::control::cast::list_help::hold",
    ),
];
