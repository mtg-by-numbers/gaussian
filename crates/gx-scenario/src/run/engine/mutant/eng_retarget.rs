// group: EngRetarget + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_retarget`: the engine point for the
//! candidates of a changed target (CR 115.7a). A variant is a one-line wrong
//! branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngRetarget;
    /// `CHANGE_TARGETS` does nothing, as the engine did before it was built:
    /// no decision is posed and the spell keeps its target (CR 115.7a).
    ChangeTargetsIgnored,
    /// A target an effect changes may be an object with shroud, which no
    /// spell may target: the candidate test lets it through (CR 115.7a).
    RetargetOffersShroud,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ChangeTargetsIgnored, "change-targets-ignored"),
    (M::RetargetOffersShroud, "retarget-offers-shroud"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ChangeTargetsIgnored,
        &["115.7a"],
        &["a-changed-target-is-chosen-only-among-legal-targets"],
    ),
    (
        M::RetargetOffersShroud,
        &["115.7a"],
        &["a-changed-target-is-chosen-only-among-legal-targets"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ChangeTargetsIgnored, "gx-core::exec::faces"),
    (M::RetargetOffersShroud, "gx-core::target"),
];
