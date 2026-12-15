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
    /// The copy's kept target is offered at a later target of the same word
    /// even when the copy has chosen it for an earlier one, and the answer is
    /// then refused (CR 115.3, 115.7 broken).
    CopyKeptTargetMayRepeat,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CopyTargetMustChange, "copy-target-must-change"),
    (M::CopyKeptTargetMayRepeat, "copy-kept-target-may-repeat"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CopyTargetMustChange,
        &["707.10c", "115.7d"],
        &["a-copys-target-that-became-illegal-may-be-kept"],
    ),
    (
        M::CopyKeptTargetMayRepeat,
        &["115.7"],
        &["a-divided-copys-kept-target-is-not-offered-after-it-was-chosen-again"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CopyTargetMustChange, "gx-core::control::cast::resolving"),
    (M::CopyKeptTargetMayRepeat, "gx-core::control::cast::resolving"),
];
