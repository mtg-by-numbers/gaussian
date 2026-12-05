//! `gx-scenario::run::engine::mutant::r4_kw`: engine points for keyword rules
//! (CR 702.11e). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a
//! `HOMES` row and the `on(..)` call site.

group! {
    R4Kw;
    /// Losing hexproof leaves every "hexproof from [quality]" in place
    /// (CR 702.11e).
    HexproofLossKeepsHexproofFrom,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::HexproofLossKeepsHexproofFrom,
    "hexproof-loss-keeps-hexproof-from",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::HexproofLossKeepsHexproofFrom,
    &["702.11e"],
    &["losing-hexproof-loses-hexproof-from"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::HexproofLossKeepsHexproofFrom, "gx-view::chars")];
