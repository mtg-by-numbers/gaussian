// group: CrLeftB + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_left_b`: a wrong engine of its own for
//! ids earlier batches of #4806 left open (CR 300.2, 305.2b, 305.8, 707.10a,
//! 709.4d). Each breaks one thing its rule says that the neighbour's kill does
//! not. A wrong compile (`toggle`, read by `cr_compile`'s `compile_toggle`) or
//! an engine point (`POINTS`); compiled in a debug build only.

group! {
    CrLeftB;
    /// An object that is a land and another card type answers a type test as
    /// a land only, so a "creature" effect misses a land creature (CR 300.2).
    LandHidesOtherTypes,
    /// A static play permission offers a land after the turn's land plays are
    /// spent (CR 305.2b).
    PermissionLandIgnoresLimit,
    /// A nonbasic land with a basic land type is read as a basic land, so the
    /// singleton rule lets 99 of it into a deck (CR 305.8).
    BasicLandTypeIsBasic,
    /// A copy off the stack and the battlefield ceases only in a graveyard, so
    /// the copy of a spell that exiles itself stays in exile (CR 707.10a).
    CopyCeasesOnlyInGraveyard,
    /// A fused split spell on the stack has the colours of its first half
    /// alone (CR 709.4d).
    FusedColoursFirstHalf,
}

/// The `gx_state::mutant::on` name each engine variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LandHidesOtherTypes, "type-filter-land-hides-others"),
    (M::PermissionLandIgnoresLimit, "land-permission-ignores-limit"),
    (M::CopyCeasesOnlyInGraveyard, "copy-ceases-only-in-graveyard"),
    (M::FusedColoursFirstHalf, "fused-colours-first-half"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::BasicLandTypeIsBasic => Some("basic-land-type-is-basic"),
        _ => None,
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: the one CR id and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LandHidesOtherTypes,
        &["300.2"],
        &["an-object-with-two-card-types-matches-both-filters"],
    ),
    (
        M::PermissionLandIgnoresLimit,
        &["305.2b"],
        &["play-lands-from-your-graveyard"],
    ),
    (
        M::BasicLandTypeIsBasic,
        &["305.8"],
        &["a-real-dual-land-with-basic-types-is-not-a-basic-land"],
    ),
    (
        M::CopyCeasesOnlyInGraveyard,
        &["707.10a"],
        &["a-spell-copy-that-exiles-itself-ceases-to-exist"],
    ),
    (
        M::FusedColoursFirstHalf,
        &["709.4d"],
        &["fuse-the-fused-spell-has-the-combined-mana-value"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::LandHidesOtherTypes, "gx-view::chars"),
    (M::PermissionLandIgnoresLimit, "gx-core::legal"),
    (M::BasicLandTypeIsBasic, "gx-compile::layout::identity"),
    (M::FusedColoursFirstHalf, "gx-view::chars"),
];
