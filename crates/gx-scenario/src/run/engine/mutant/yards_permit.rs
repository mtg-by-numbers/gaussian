// group: YardsPermit + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::yards_permit`: wrong engines of a permission to play cards out of every
//! player's graveyard (CR 101.1, 305.1), and of the "when you do" of a permission (CR 603.12).

group! {
    YardsPermit;
    /// No spell is cast out of another player's graveyard.
    YardsSpellOfOnesOwn,
    /// No land is played out of another player's graveyard.
    YardsLandOfOnesOwn,
    /// Nothing hears that a permission was used, so "when you do" does nothing.
    PermissionUsedUnheard,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::YardsSpellOfOnesOwn, "yards-permit-of-ones-own"),
    (M::YardsLandOfOnesOwn, "yards-permit-land-of-ones-own"),
    (M::PermissionUsedUnheard, "permission-used-unheard"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::YardsSpellOfOnesOwn,
        &["101.1"],
        &[
            "a-real-creature-plays-a-land-and-a-spell-out-of-other-players-graveyards",
            "a-real-creature-opens-the-graveyards-in-its-players-turns-alone",
        ],
    ),
    (
        M::YardsLandOfOnesOwn,
        &["101.1"],
        &["a-real-creature-plays-a-land-and-a-spell-out-of-other-players-graveyards"],
    ),
    (
        M::PermissionUsedUnheard,
        &["101.1"],
        &[
            "a-real-creature-plays-an-artifact-land-off-the-library-and-makes-a-food",
            "a-real-creature-casts-one-historic-spell-off-the-library-and-plays-no-land",
            "a-real-land-off-the-library-is-played-with-the-use-though-another-permission-is-there",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::YardsSpellOfOnesOwn,
        "gx-core::control::cast::origin::top_permit::each_turn",
    ),
    (
        M::YardsLandOfOnesOwn,
        "gx-core::control::cast::origin::top_permit::lands",
    ),
    (
        M::PermissionUsedUnheard,
        "gx-core::control::cast::origin::top_permit::each_turn",
    ),
];
