// group: ProtectionEndless + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::protection_endless`: the engine point for protection beside a prevention that is never used up
//! (`gx-core::replace::protection`; CR 616.1, 702.16e). A variant is a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    ProtectionEndless;
    /// A shield for all of the damage is ordered against protection (wrong, CR 616.1: either order leaves no damage).
    EndlessShieldOrdered,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::EndlessShieldOrdered, "protection-orders-endless-shields")];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EndlessShieldOrdered,
    &["702.16e"],
    &["protection-beside-a-shield-for-all-damage-is-not-asked-about"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::EndlessShieldOrdered, "gx-core::replace")];
