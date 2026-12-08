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
