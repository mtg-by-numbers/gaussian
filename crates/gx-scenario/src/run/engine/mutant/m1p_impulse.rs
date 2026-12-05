//! `gx-scenario::run::engine::mutant::m1p_impulse`: the wrong engines of the
//! M1P-1 lane (impulse draw). An engine point is a one-line wrong branch in
//! `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

use super::hooks::Hooks;

group! {
    M1pImpulse;
    /// A permission an impulse exile left a card outlives its window: the
    /// listing treats every row of the seat as open whatever turn or step
    /// it is (CR 611.2a, 513.1). Engine point `impulse-window-outlives` in
    /// `gx-core::control::cast::origin::exile_permit`.
    ImpulseWindowOutlives,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ImpulseWindowOutlives, "impulse-window-outlives")];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ImpulseWindowOutlives,
    &["601.3", "513.1", "305.2", "111.10t"],
    &[
        "exiled-cards-playable-until-a-window-ends",
        "a-land-exiled-this-way-is-played-as-the-land-drop",
        "a-junk-token-exiles-the-top-card-to-play",
    ],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::ImpulseWindowOutlives,
    "gx-core::control::cast::origin::exile_permit",
)];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
