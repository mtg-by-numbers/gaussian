//! `gx-scenario::run::engine::mutant::r5_effects`: engine points for
//! continuous and one-shot effects (CR 610.3d). A variant is a one-line wrong
//! branch in the engine behind `gx_state::mutant::on("name")`; `CoreEngine`
//! turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    R5Effects;
    /// The "until" returns of one event run one per trigger step instead of
    /// into one held batch, so the returning objects do not see each other
    /// enter (CR 610.3d, 603.6a).
    UntilReturnsOneAtATime,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::UntilReturnsOneAtATime, "until-returns-one-at-a-time")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::UntilReturnsOneAtATime,
    &["610.3d"],
    &["two-until-returns-from-one-event-enter-together"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::UntilReturnsOneAtATime, "gx-core::control::trigger::until")];
