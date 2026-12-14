// group: CopyKeepsTarget + HOMES + SCOPED + POINTS
//! Engine points: a copy's new targets (CR 707.10c, 115.7d), each a one-line
//! wrong branch in `gx-core::control::cast::resolving` behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    CopyKeepsTarget;
    /// The choice of new targets for a copy lists only the legal candidates,
    /// so a target that has become illegal cannot be left as it is (CR 707.10c,
    /// 115.7d broken).
    CopyTargetMustChange,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::CopyTargetMustChange, "copy-target-must-change")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CopyTargetMustChange,
    &["707.10c", "115.7d"],
    &["a-copys-target-that-became-illegal-may-be-kept"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::CopyTargetMustChange,
    "gx-core::control::cast::resolving",
)];
