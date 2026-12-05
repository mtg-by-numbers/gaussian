//! `gx-scenario::run::engine::mutant::eng_kick`: engine points for a kicker
//! whose cost sacrifices permanents (CR 702.33a, 118.3, 601.2h). A variant is
//! a one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build
//! only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a `HOMES` row
//! and the `on(..)` call site.

group! {
    EngKick;
    /// `payable` offers the kick without testing that the caster controls
    /// enough permanents to sacrifice for it (CR 702.33a, 601.2b, 118.3).
    KickSacrificeUnchecked,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::KickSacrificeUnchecked, "kick-sacrifice-unchecked")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::KickSacrificeUnchecked,
    &["702.33a", "118.3", "601.2h"],
    &["a-sacrifice-kicker-is-offered-only-with-something-to-sacrifice"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::KickSacrificeUnchecked, "gx-core::control::cast::kick_cost")];
