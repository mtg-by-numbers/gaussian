//! `gx-scenario::run::engine::mutant::m1p_behold`: the wrong engines of the
//! M1P-13a lane's behold cost (CR 701.4a). Each is an engine point: a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`,
//! turned on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only. To add one: a variant, a
//! `POINTS` row, a `SCOPED` row, a `HOMES` row and the `on(..)` call site.

use super::hooks::Hooks;

group! {
    M1pBehold;
    /// A behold cost reads the battlefield only, never its payer's hand
    /// (CR 701.4a). Engine point `behold-hand-unread`.
    BeholdHandUnread,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::BeholdHandUnread, "behold-hand-unread")];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::BeholdHandUnread,
    &["701.4a"],
    &["a-real-behold-takes-a-permanent-or-a-card-in-hand"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::BeholdHandUnread,
    "gx-core::control::activate::costs::yard",
)];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
