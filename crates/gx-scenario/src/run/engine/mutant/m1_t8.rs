//! `gx-scenario::run::engine::mutant::m1_t8`: the wrong engines of the
//! M1T-8 lane (CR 615.1, 615.2, 508.1b).
//!
//! - `ShieldIgnoresSourceFilter`: a shield a resolution created prevents the
//!   damage of every source, not only the sources its definition passes
//!   (CR 615.2). The wrong engine serves the definition with no source
//!   clause (`super::super::program::repl`).
//! - `AttackingAnywhere`: "attacking you" in a filter matches any attacker,
//!   a creature attacking another seat included (CR 508.1b).

use super::hooks::Hooks;

group! {
    M1T8;
    ShieldIgnoresSourceFilter,
    AttackingAnywhere,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it: none unscoped, since both break one card-table word a sibling
/// scenario of the same id does not use.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ShieldIgnoresSourceFilter,
        &["615.1"],
        &["a-spell-prevents-combat-damage-from-non-spiders"],
    ),
    (
        M::AttackingAnywhere,
        &["508.1b", "508.6"],
        &["attacking-you-is-the-seat-not-any-attacker"],
    ),
];

/// The module (or mechanism) each wrong engine breaks, as its rule-map row
/// homes it.
pub const HOMES: &[(M, &str)] = &[
    (M::ShieldIgnoresSourceFilter, "gx-view::repl_index"),
    (M::AttackingAnywhere, "gx-prog::filter"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): both read the program and the combat table through the
/// engine itself, so no snapshot and no `ext` hook.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
