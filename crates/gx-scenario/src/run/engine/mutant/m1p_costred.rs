//! `gx-scenario::run::engine::mutant::m1p_costred`: the wrong engines of the
//! M1P-13b lane and of M1DB-3 (CR 601.2a, 601.2f, 118.7). Each is an engine
//! point: a one-line wrong branch in `gx-core` behind
//! `gx_state::mutant::on("name")`, turned on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build
//! only. To add one: a variant, a `POINTS` row, a `SCOPED` row, a `HOMES` row
//! and the `on(..)` call site.

use super::hooks::Hooks;

group! {
    M1pCostred;
    /// A graveyard-counting reduction listed from that graveyard counts the
    /// card being cast (CR 601.2a). Engine point `yard-count-counts-itself`.
    YardCountCountsItself,
    /// A conditional reduction ("costs {1} less if you control a Wizard")
    /// applies whether its condition holds or not (CR 601.2f). Engine point
    /// `cost-condition-ignored`.
    CostConditionIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::YardCountCountsItself, "yard-count-counts-itself"),
    (M::CostConditionIgnored, "cost-condition-ignored"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::YardCountCountsItself,
        &["601.2a"],
        &["a-graveyard-count-reduction-cast-from-the-graveyard-skips-itself"],
    ),
    (
        M::CostConditionIgnored,
        &["601.2f"],
        &["a-spell-costs-less-while-you-control-a-subtype"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::YardCountCountsItself, "gx-core::control::cast::affinity"),
    (M::CostConditionIgnored, "gx-core::control::cast::affinity"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
