//! `gx-scenario::run::engine::mutant::pb1`: the wrong engine of the partial
//! burndown lane 1 (CR 500.5a). A fixture, never a game.
//!
//! - `EocIsEndOfTurn` gives an `eoc` effect the until-end-of-turn duration
//!   (CR 611.2a) instead of until end of combat (500.5a), so it lasts into the
//!   postcombat main phase.
//!
//! The lane's Equipment faults (CR 301.5d, 301.5e) are engine points now:
//! `AttachedFollowsHostControl` (`rules_r7`) and `EffectAttachIgnoresEnchant`
//! (`lo7_more`) carry their rows.

use super::hooks::Hooks;

group! {
    Pb1;
    /// An `eoc` effect lasts until end of turn, not until end of combat
    /// (CR 500.5a broken).
    EocIsEndOfTurn,
}

/// This group's wrong engines: each is one guard proved by the scenario
/// written for it, so none is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::EocIsEndOfTurn,
    &["500.5a"],
    &["until-end-of-combat-lasts-through-the-end-of-combat-step"],
)];

/// The module each wrong engine breaks (`Mutation::homes`): none, the card
/// table fault is the harness's own.
pub const HOMES: &[(M, &str)] = &[];

/// The snapshot and hook plan: the program fault reads no snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::ext(false, false, false)
}

impl Hooks for M {}
