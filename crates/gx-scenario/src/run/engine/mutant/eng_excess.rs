// group: EngExcess + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_excess`: the engine point for the
//! excess damage a damage trigger reads (CR 120.10). A variant is a one-line
//! wrong branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngExcess;
    /// The excess damage is read against each source's own damage, not the
    /// whole event batch, so two sources that are each under lethal damage
    /// together show none (CR 120.10 broken).
    ExcessReadPerSource,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ExcessReadPerSource, "excess-per-source")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ExcessReadPerSource,
    &["120.10"],
    &["excess-damage-is-read-over-the-whole-batch"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::ExcessReadPerSource, "gx-core::trigger::dmgtrig")];
