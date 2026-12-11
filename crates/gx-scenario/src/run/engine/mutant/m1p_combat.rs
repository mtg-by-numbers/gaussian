//! `gx-scenario::run::engine::mutant::m1p_combat`: the wrong engines of the
//! M1P-10 lane. Seam stub (M1P-0a): the lane adds its variants, `ALL` and
//! `SCOPED` rows, `HOMES` rows and [`Hooks`] methods here, and its
//! snapshot needs in [`plan`]; no other file under `mutant/` changes.

use super::hooks::Hooks;

group! {
    M1pCombat;
    /// "Controlled by the defending player" compiles to "controlled by an
    /// opponent": a creature of a seat the source does not attack is a legal
    /// target (CR 506.2 broken).
    DefendingIsAnyOpponent,
    /// "Whenever one or more creatures you control attack" lowers to one
    /// trigger per attacking creature: a declaration of two creatures
    /// triggers twice (wrong, CR 508.3d).
    AttackBatchPerAttacker,
    /// "Its controller" on an attack trigger lowers to `PlayerRef::ActivePlayer`
    /// instead of `PlayerRef::ControllerOf(ObjRef::EventSubject)`, reading the
    /// attacking player at trigger time instead of the creature's controller at
    /// resolution time (wrong, CR 508.3a, 608.2h).
    AttackControllerIsActive,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DefendingIsAnyOpponent,
        &["506.2"],
        &["an-attackers-defending-player-is-the-seat-it-attacks"],
    ),
    (
        M::AttackBatchPerAttacker,
        &["508.3d"],
        &["one-or-more-creatures-you-control-attack-triggers-once"],
    ),
    (
        M::AttackControllerIsActive,
        &["508.3a", "608.2h"],
        &["an-attack-trigger-reads-the-attacking-creatures-controller-on-resolution"],
    ),
];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DefendingIsAnyOpponent, "gx-prog::filter"),
    (M::AttackBatchPerAttacker, "gx-front::lower::lanes::m1p_combat"),
    (M::AttackControllerIsActive, "gx-front::lower::filter"),
];

/// The wrong-compile toggle a mutant turns on in `gx_front::toggle` and
/// `gx_compile::toggle` (`None` for an engine hook).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::DefendingIsAnyOpponent => None,
        M::AttackBatchPerAttacker => Some("attack-batch-per-attacker"),
        M::AttackControllerIsActive => Some("attack-controller-is-active"),
    }
}

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): every snapshot and both `ext` hooks until the lane
/// narrows it.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {}
