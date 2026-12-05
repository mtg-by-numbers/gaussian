//! `gx-scenario::run::engine::mutant::m1p_addcost`: the wrong engines of the
//! M1P-13a lane (CR 601.2b, 118.8). Each is an engine point: a one-line wrong
//! branch in `gx-core` behind `gx_state::mutant::on("name")`, turned on for
//! each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in
//! a debug build only. To add one: a variant, a `POINTS` row, a `SCOPED`
//! row, a `HOMES` row and the `on(..)` call site.

use super::hooks::Hooks;

group! {
    M1pAddcost;
    /// A required cost paid one way of two ("sacrifice a creature or pay
    /// {3}{B}") skips its mana when the caster chose it (CR 118.8). Engine
    /// point `cost-choice-mana-unpaid`.
    CostChoiceManaUnpaid,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::CostChoiceManaUnpaid, "cost-choice-mana-unpaid")];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CostChoiceManaUnpaid,
    &["601.2b"],
    &["an-additional-cost-choice-is-paid-at-casting"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::CostChoiceManaUnpaid,
    "gx-core::control::cast::required_cost",
)];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
