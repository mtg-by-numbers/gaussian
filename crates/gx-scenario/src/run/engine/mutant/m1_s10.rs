//! `gx-scenario::run::engine::mutant::m1_s10`: the wrong engines of the
//! M1S-10 lane. Seam stub (SEAM-M1): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1S10;
    /// A spell castable "only if you've been attacked this step" is offered to
    /// every player in the declare attackers step, attacked or not (CR 601.3,
    /// 508.1). Engine point in `gx-core::control::cast::turn_bound`.
    AttackedSeatIgnored,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AttackedSeatIgnored, "cast-when-attacked-any-seat"),
];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AttackedSeatIgnored,
        &["601.3"],
        &["a-real-spell-cast-only-by-the-attacked-player"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AttackedSeatIgnored, "gx-core::control::cast::turn_bound"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
