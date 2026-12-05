//! `gx-scenario::run::engine::mutant::r5_misc`: engine points for the layer
//! system (CR 613.5). A variant is a one-line wrong branch in the engine
//! behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS` name
//! on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    R5Misc;
    /// A built `chars` view is never refreshed when asked for, so a change
    /// of a continuous effect (its source left) is not applied at once
    /// (CR 613.5).
    LayersNotReapplied,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::LayersNotReapplied, "layers-not-reapplied")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::LayersNotReapplied,
    &["613.5"],
    &["a-static-effect-ends-when-its-source-leaves"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::LayersNotReapplied, "gx-view::derive")];
