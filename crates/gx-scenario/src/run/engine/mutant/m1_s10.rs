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
    /// The same restriction asks only the attackers still on the battlefield,
    /// so a player whose lone attacker was destroyed in the step may no longer
    /// cast it (CR 508.1, 508.6, 400.7). Engine point in
    /// `gx-core::control::cast::turn_bound`.
    AttackedMemoryLost,
    /// The declaration remembers one attacked player, not each, so the second
    /// one may not cast it (CR 508.1, 508.6). Engine point in
    /// `gx-core::control::combat::attack_tap`.
    OneAttackedSeatRemembered,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AttackedSeatIgnored, "cast-when-attacked-any-seat"),
    (M::AttackedMemoryLost, "cast-when-attacked-permanents-only"),
    (M::OneAttackedSeatRemembered, "attacked-memory-one-seat"),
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
    (
        M::AttackedMemoryLost,
        &["601.3"],
        &["a-spell-for-the-attacked-stays-castable-when-the-attacker-dies"],
    ),
    (
        M::OneAttackedSeatRemembered,
        &["601.3"],
        &["a-spell-for-the-attacked-asks-the-declaration-not-the-attackers"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::AttackedSeatIgnored, "gx-core::control::cast::turn_bound"),
    (M::AttackedMemoryLost, "gx-core::control::cast::turn_bound"),
    (M::OneAttackedSeatRemembered, "gx-core::control::combat::attack_tap"),
];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
