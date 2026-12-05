//! `gx-scenario::run::engine::mutant::eng_control`: engine points for the
//! control follow (CR 800.4c). A variant is a one-line wrong branch behind
//! `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    EngControl;
    /// A control effect that ends after the default controller left hands the
    /// object back to the departed seat instead of exiling it (CR 800.4c).
    ControlRevertsToDeparted,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(
    M::ControlRevertsToDeparted,
    "control-reverts-to-departed-seat",
)];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ControlRevertsToDeparted,
    &["800.4c"],
    &["a-control-effect-ending-after-its-default-controller-left-exiles-it"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::ControlRevertsToDeparted,
    "gx-core::control::follow::sync_at",
)];
