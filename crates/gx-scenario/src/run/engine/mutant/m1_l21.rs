//! `gx-scenario::run::engine::mutant::m1_l21`: the wrong engines of the
//! M1L-21 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1L21;
    /// A counted entry counts nothing: "enters with a counter for each card
    /// in your graveyard" puts no counter on the permanent (CR 614.1c, 122.6,
    /// 614.12).
    CountedEntryZero,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::CountedEntryZero,
    &["614.1c", "122.6"],
    &["enters-with-a-counter-per-graveyard-card"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
///
/// `CountedEntryZero` rewrites the card-table row (`program::cr2_pwbattle`), so
/// no earlier store is saved and no store hook runs.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {}
