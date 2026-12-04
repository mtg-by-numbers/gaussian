//! `gx-scenario::run::engine::mutant::rules_scn_508_607`: the wrong engines of
//! the rules chunk for CR 508 to 607 (attacking, casting, activating, triggers, mana abilities, linked abilities). Each breaks one
//! mechanism of `gx-core`, `gx-view` or `gx-state` (its `HOMES` row), scoped
//! to the scenarios that prove it.

use super::hooks::Hooks;

group! {
    RulesScn508;
}

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`).
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
