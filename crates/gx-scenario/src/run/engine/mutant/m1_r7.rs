//! `gx-scenario::run::engine::mutant::m1_r7`: the wrong engines of the
//! M1R-7 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1R7;
    /// `same_name` counts every candidate of the leg's filter whatever its
    /// name: "three lands" instead of "three lands with the same name"
    /// (CR 602.5b, 201.2).
    SameNameCountsAll,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::SameNameCountsAll, "same-name-counts-all")];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::SameNameCountsAll,
    &["602.5b", "201.2"],
    &["an-ability-activated-only-with-three-lands-of-one-name"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::SameNameCountsAll,
    "gx-core::control::activate::costs::requires",
)];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
