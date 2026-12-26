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
    // #2726 (D-LABEL append)
    /// Remove one counter for each 1 damage prevented (at most the counters it
    /// has); with the damage of simultaneous sources summed (CR 615.5, 122.1).
    RemoveThatMany,
}

/// What a [`Repl::PreventDamageThen`](crate::ability::Repl::PreventDamageThen)
/// does with the damage it prevented (CR 615.5). #2726.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DamageThen {
    /// The controller gains that much life.
    GainLife,
    /// The controller mills `n` times that many cards (CR 701.17a).
    Mill(u8),
    /// The controller exiles that many cards from the top of their library.
    ExileTop,
}

/// What a [`Repl::PreventDamageFrom`](crate::ability::Repl::PreventDamageFrom)
/// does with the damage it prevented (CR 615.5). #2726.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FromThen {
    /// Each opponent of the controller mills `n` times that many cards
    /// (CR 701.17a).
    EachOpponentMills(u8),
    /// The controller creates that many of this token, one of the face's
    /// `count` 1 (CR 111.2).
    Tokens(Box<crate::tokens::CreateTokens>),
}

/// The destination of a [`Repl::RedirectDamage`] (CR 614.9). #3479.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RedirectTo {
    /// The permanent the replacement belongs to.
    Source,
    /// The controller of the replacement's source.
    Controller,
    /// The permanent the replacement's source is attached to (#2726).
    AttachedHost,
    /// The controller of the damage source (CR 614.9, 113.7a).
    SourceController,
    /// Target `i` of the resolving spell or ability (CR 614.9).
    Target(u8),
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

/// What a [`DamageEdit`] does to each damage event (CR 614.1a, 615.1). #2726.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DamageHow {
    /// The damage is multiplied: "deals double that damage instead".
    Times(u8),
    /// Half of it is prevented, rounded up; the rest is dealt (CR 615.1).
    PreventHalfUp,
    // #7307 (D-LABEL append)
    /// That much plus a number is dealt (CR 614.1a).
    Plus(u8),
    /// That much minus a number is dealt, which prevents nothing (CR 614.1a).
    Minus(u8),
    /// Half of it, rounded down, is dealt, which prevents nothing (CR 614.1a).
    HalfDown,
}

/// A static change of damage of one class, over any source filter and
/// recipients: [`Repl::DamageEdit`](crate::ability::Repl::DamageEdit). #2726.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DamageEdit {
    /// The sources whose damage is changed.
    pub sources: Filter,
    /// The objects it applies to as recipients, if any.
    pub objects: Option<Filter>,
    /// The players it applies to as recipients, if any.
    pub players: Option<crate::filter::PlayerSet>,
    /// Combat damage, noncombat damage or both (CR 120.2).
    pub kind: DamageClass,
    /// The change.
    pub how: DamageHow,
}

/// "The next time a source would deal damage this turn" with what then happens
/// ([`Effect::NextTimeFrom`](crate::effect::Effect::NextTimeFrom); CR 615.8). #3479.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NextTime {
    /// The one source.
    pub from: NextSource,
    /// Who or what the damage would be dealt to, `None` for anything.
    pub to: Option<crate::effect::Recipient>,
    /// What happens to the damage.
    pub then: NextThen,
}

/// The source a [`NextTime`] names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NextSource {
    /// A source passing the filter, chosen as the effect resolves (CR 609.7a).
    Chosen(Filter),
    /// This object (CR 609.7).
    Object(crate::filter::ObjRef),
}

/// What happens to the damage of a [`NextTime`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NextThen {
    /// It is prevented.
    Prevented,
    /// It is prevented and the effect's controller gains that much life (CR 615.5).
    GainLife,
    /// It is prevented and the effect's controller exiles that many cards from the
    /// top of their library (CR 615.5).
    ExileTop,
    /// It is dealt to the source's controller instead (CR 614.9).
    ToItsController,
    /// All damage that source would deal this turn is prevented (CR 615.1).
    AllThisTurn,
}
