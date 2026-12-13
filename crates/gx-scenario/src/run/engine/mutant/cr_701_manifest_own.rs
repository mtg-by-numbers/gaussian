// group: Cr701ManifestOwn + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_701_manifest_own`: a wrong engine of
//! its own for the manifest ids that follow from a real card (#4823). Each
//! variant turns on an engine point that breaks the one rule and nothing else
//! the scenario cites. Compiled in a debug build only.

group! {
    Cr701ManifestOwn;
    /// A manifested creature card turns face up for nothing (CR 701.40b).
    TurnUpFree,
    /// A manifested card with morph turns up by its morph cost only (CR 701.40c).
    MorphManaWayUnoffered,
    /// A manifested card with disguise turns up by its disguise cost only (CR 701.40d).
    DisguiseManaWayUnoffered,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TurnUpFree, "manifest-turn-up-free"),
    (
        M::MorphManaWayUnoffered,
        "manifest-morph-mana-way-unoffered",
    ),
    (
        M::DisguiseManaWayUnoffered,
        "manifest-disguise-mana-way-unoffered",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: the one CR id and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TurnUpFree,
        &["701.40b"],
        &["a-real-exile-spell-manifest-turns-up-for-its-cost"],
    ),
    (
        M::MorphManaWayUnoffered,
        &["701.40c"],
        &["a-real-manifested-morph-card-turns-up-for-its-mana-cost"],
    ),
    (
        M::DisguiseManaWayUnoffered,
        &["701.40d"],
        &["a-real-manifested-disguise-card-turns-up-for-its-mana-cost"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TurnUpFree, "gx-core::control::special"),
    (M::MorphManaWayUnoffered, "gx-core::control::special"),
    (
        M::DisguiseManaWayUnoffered,
        "gx-core::control::special",
    ),
];
