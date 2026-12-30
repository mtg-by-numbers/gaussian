// group: CardOwnCreatureTypes + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::card_own_creature_types`: wrong compile and runtime
//! engine points for creature-type CDAs (CR 604.3, 205.3m, 613.1d, 707.9d, 702.140e).

group! {
    CardOwnCreatureTypes;
    /// The creature-type CDA is dropped: the face keeps only its printed subtypes (wrong,
    /// CR 604.3a, 205.3m).
    OwnCreatureTypesDropped,
    /// Mutating onto a copy whose exception replaced creature types resurrects changeling
    /// from the lower card (wrong, CR 707.9d, 702.140e).
    MergedLowerKeepsDroppedChangeling,
}

/// The compile toggle of a wrong compile in this group.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::OwnCreatureTypesDropped => Some("card-own-creature-types-dropped"),
        _ => None,
    }
}

/// Runtime engine points in `gx-view`.
pub const POINTS: &[(M, &str)] = &[(
    M::MergedLowerKeepsDroppedChangeling,
    "merged-lower-keeps-dropped-changeling",
)];

/// No wrong engine is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OwnCreatureTypesDropped,
        &["604.3a"],
        &[
            "a-real-party-beast-has-its-creature-types-in-every-zone-and-adds-mana",
            "a-real-party-beast-under-a-merged-creature-shares-its-party-types",
            "a-real-party-boss-drains-defending-player-and-makes-treasures-for-its-party",
            "a-real-party-guide-reveals-and-finds-a-shared-type-when-kicked",
            "a-real-party-guide-uses-last-known-types-and-handles-no-match",
            "a-real-party-scout-costs-less-for-its-party-and-has-vigilance",
            "a-real-all-kin-has-every-creature-type-in-every-zone-and-survives-ability-loss",
        ],
    ),
    (
        M::MergedLowerKeepsDroppedChangeling,
        &["707.9d"],
        &["a-real-frog-copy-of-all-creature-types-mutated-on-top-stays-only-top-type"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::OwnCreatureTypesDropped, "gx-compile::layout"),
    (M::MergedLowerKeepsDroppedChangeling, "gx-view::chars::copy"),
];
