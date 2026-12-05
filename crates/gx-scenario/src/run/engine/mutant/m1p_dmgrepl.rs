//! `gx-scenario::run::engine::mutant::m1p_dmgrepl`: the wrong engines of the
//! M1P-8a lane. Seam stub (M1P-0a): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1pDmgrepl;
    /// An opponents-only doubler also doubles damage to its own controller
    /// and their permanents: its affected filter passes everything (CR 614.1a).
    DoublerHitsOwn,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::DoublerHitsOwn, "damage-doubler-hits-own")];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::DoublerHitsOwn,
    &["616.1"],
    &["two-damage-doublers-apply-in-order"],
)];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::DoublerHitsOwn,
    "gx-core::replace::damage_amount::affected_obj",
)];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
