//! `gx-ir::shield`: the typed IR: damage prevention by a shield (CR 615).
//!
//! An [`Effect::CreateShield`](crate::effect::Effect::CreateShield) makes one
//! shield for the turn: it prevents the damage sources passing `sources` would
//! deal, all of it when `combat_only` is unset and only the combat damage when
//! it is set (CR 615.1, 615.3).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Filter;

/// A shield an effect makes for the turn (CR 615.1).
///
/// Every derive [`Body`](crate::effect::Body) has but `Default`: `Filter` has
/// none (`Target` sets the crate's precedent), and a defaulted `sources`
/// filter would be a shield over every damage source.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CreatedShield {
    /// The sources whose damage it prevents.
    pub sources: Filter,
    /// It prevents combat damage only (CR 615.1).
    pub combat_only: bool,
    /// Its rider: "You gain life equal to the damage prevented this way",
    /// run right after each prevention (CR 615.5).
    pub gain_prevented: bool,
}

/// Damage prevention over objects, for the turn (CR 615.1a).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PreventToObject {
    /// The objects whose damage is prevented.
    pub set: crate::filter::ObjSet,
    /// Only combat damage is prevented (CR 615.1a).
    pub combat_only: bool,
}

/// What a [`Repl::PreventDamageCounters`] does to the recipient's +1/+1
/// counters (CR 615.5, 122.1). #2726.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CounterRider {
    /// Remove one counter, however much damage it was.
    RemoveOne,
    /// Put one counter for each 1 damage prevented.
    PutPerPrevented,
}

/// The destination of a [`Repl::RedirectDamage`] (CR 614.9). #3479.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RedirectTo {
    /// The permanent the replacement belongs to.
    Source,
    /// The controller of the replacement's source.
    Controller,
}

/// Which damage a prevention applies to (CR 120.2, 510.2). M1P-0d.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DamageClass {
    /// Combat and noncombat damage.
    Any,
    /// Combat damage only (CR 510.2).
    Combat,
    /// Noncombat damage only.
    Noncombat,
}
