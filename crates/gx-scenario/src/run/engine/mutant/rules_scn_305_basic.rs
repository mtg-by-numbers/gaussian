// group: Rules305Basic + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::rules_scn_305_basic`: the wrong card
//! table for a basic land type's intrinsic mana ability (CR 305.6) and the
//! engine point for layer-4 basic-land-type ability replacement (CR 305.7).

group! {
    Rules305Basic;
    /// A basic land type grants no mana ability: a land typed Forest with no
    /// printed ability adds nothing (CR 305.6 broken).
    IntrinsicManaDropped,
    /// Setting a land's subtype to a basic land type in layer 4 keeps its
    /// printed abilities instead of removing them (wrong, CR 305.7).
    BasicLandSetKeepsAbilities,
    /// A permanent that is no longer of a basic land type keeps the type's
    /// printed mana ability (wrong, CR 305.6).
    LandTypeManaOutlivesType,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::BasicLandSetKeepsAbilities,
        "basic-land-set-keeps-abilities",
    ),
    (
        M::LandTypeManaOutlivesType,
        "land-type-mana-outlives-the-type",
    ),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::IntrinsicManaDropped,
        &["305.6"],
        &["a-basic-land-type-gives-its-mana-ability"],
    ),
    (
        M::BasicLandSetKeepsAbilities,
        &["305.7"],
        &[
            "setting-a-basic-land-type-replaces-printed-abilities",
            "a-real-card-replaces-basic-land-types",
        ],
    ),
    (
        M::LandTypeManaOutlivesType,
        &["305.6"],
        &[
            "a-real-copy-of-a-land-creature-that-is-only-an-artifact-has-no-land-types-mana",
            "a-land-creature-that-is-an-enchantment-alone-loses-its-land-types-mana",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BasicLandSetKeepsAbilities, "gx-view::chars"),
    (M::LandTypeManaOutlivesType, "gx-view::act_sets::basic"),
];
