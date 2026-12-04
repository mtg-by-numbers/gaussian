//! `gx-scenario::run::engine::mutant::m1_t14b`: the wrong engines of the
//! M1T-14b lane. A static pump reads the greatest mana value among its
//! controller's commanders (CR 202.3, 613.4c, 903.3); this group reads the
//! partner commanders' values added instead.

use super::hooks::Hooks;

group! {
    M1T14b;
    /// Two partner commanders' mana values are added instead of the greatest
    /// one being read (CR 903.3c: a two-commander deck's commanders are
    /// separate objects, so the pump's amount is a maximum, never a sum).
    CommanderMvSums,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CommanderMvSums,
    &["613.4c", "202.3"],
    &["a-pump-reads-the-greatest-mana-value-among-commanders"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::CommanderMvSums, "gx-view::chars")];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it. This group reads the card table, so no store snapshot is
/// needed.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::NONE
}

impl Hooks for M {}
