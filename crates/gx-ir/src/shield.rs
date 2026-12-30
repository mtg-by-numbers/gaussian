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
    /// Put one counter for each 1 damage there was, also when it can't be prevented (CR 615.12).
    PutThatMany,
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
    // fam-replace (appended)
    /// The object this names as the effect is made (CR 611.2c, 614.9).
    Object(crate::filter::ObjRef),
    /// The controller of the permanent the replacement's source is attached to (CR 614.9).
    HostController,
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
    // fam-replace (appended)
    /// All but so much of it is prevented (CR 615.1).
    PreventAllBut(u8),
    /// It can't be prevented (CR 615.12): no replacement, but settled before any of them.
    CantBePrevented,
    // numbers (appended)
    /// Half of it is prevented, rounded down; the rest is dealt (CR 615.1).
    PreventHalfDown,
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

// fam-replace (appended)
/// A replacement or prevention effect a resolving spell or ability makes
/// ([`Effect::MakeReplacement`](crate::effect::Effect::MakeReplacement); CR 611.2, 614.1,
/// 615.1): the event it changes, the change and how long it lasts.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MadeReplacement {
    /// The event it replaces.
    pub event: MadeEvent,
    /// What it does to that event.
    pub change: MadeChange,
    /// When it ends (CR 611.2a).
    pub until: crate::continuous::Duration,
    /// Its first use ends it: "the next time" (CR 615.8).
    pub once: bool,
    /// That one use is all the damage of one time, whatever its sources are, not the damage of one of
    /// them: "the next time damage would be dealt to this creature" (CR 614.1a, 616.1).
    pub whole: bool,
    /// It is used up by that much damage: "the next N damage" (CR 615.7); of [`MadeChange::More`], what is added.
    pub amount: Option<crate::value::Value>,
    /// The damage sources its controller chooses the one source of the event among as the effect is made
    /// (CR 609.7a); `event` then names it as the pick just made. `None` when nothing is chosen.
    pub chosen: Option<crate::filter::Filter>,
    /// What its controller does right after damage was prevented this way, beside `change`, which is then a
    /// prevention alone (CR 615.5); `None` when the change says all of it.
    pub then: Option<Box<ShieldText>>,
}

/// The text that follows damage a [`MadeReplacement`] prevented, whose amount is its event's (CR 615.5).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShieldText {
    /// What is done.
    pub text: crate::effect::Body,
    /// The object or player that the text calls [`ObjRef::EventOther`](crate::filter::ObjRef::EventOther).
    pub about: ShieldTextOf,
}

/// Whom a [`ShieldText`] is about, and how often it is followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ShieldTextOf {
    /// The target of this number, as the effect was made: once for all the damage of one time.
    Target(u8),
    /// The source of the damage: once for each source.
    DamageSource,
}

/// A replacement worded as a permanent's own is ("if you would draw a card, ... instead"), made by
/// a resolving spell or ability ([`Effect::MakePrinted`](crate::effect::Effect::MakePrinted);
/// CR 611.2, 614.1).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MadePrinted {
    /// What a permanent with these words has.
    pub repl: crate::ability::Repl,
    /// The one player the effect names, whom [`repl`](Self::repl) then calls an opponent; `None`
    /// when it names nobody but its controller.
    pub on: Option<crate::filter::PlayerRef>,
    /// The one object the effect names as the effect is made, which [`repl`](Self::repl) then calls its own
    /// source (CR 611.2c); `None` when it names none.
    pub it: Option<crate::filter::ObjRef>,
    /// When it ends (CR 611.2a).
    pub until: crate::continuous::Duration,
    /// Its first use ends it: "the next time".
    pub once: bool,
    /// That one use is all the damage of one time ([`MadeReplacement::whole`]).
    pub whole: bool,
}

/// The event a [`MadeReplacement`] replaces.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MadeEvent {
    /// Damage of `kind` that sources passing `sources` would deal (CR 120.1).
    Damage {
        /// Combat damage, noncombat damage or both.
        kind: DamageClass,
        /// The sources; [`Filter::SameObject`] is one the effect names.
        sources: Filter,
        /// Who or what it would be dealt to.
        to: MadeTo,
    },
}

impl MadeEvent {
    /// What the effect names for the event to happen to, if anything.
    #[must_use]
    pub fn names(&self) -> Option<&crate::effect::Recipient> {
        match self {
            Self::Damage {
                to: MadeTo::Named(to),
                ..
            } => Some(to),
            Self::Damage { .. } => None,
        }
    }
}

/// What the event of a [`MadeReplacement`] would happen to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MadeTo {
    /// What the effect names as it is made (CR 611.2c).
    Named(crate::effect::Recipient),
    /// Every object and every player that passes as the event would happen (CR 611.2c).
    Described {
        /// The objects, `None` for no object.
        objects: Option<Filter>,
        /// The players, `None` for no player.
        players: Option<crate::filter::PlayerSet>,
    },
}

/// What a [`MadeReplacement`] does to its event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MadeChange {
    /// The damage is prevented, and what follows (CR 615.1, 615.5).
    Prevent(Option<RiderThen>),
    /// Another amount of it is dealt, or so much of it is prevented (CR 614.1a, 615.1).
    Edit(DamageHow),
    /// It is dealt to this instead (CR 614.9).
    Redirect(RedirectTo),
    /// That much damage plus [`MadeReplacement::amount`] is dealt, each time (CR 614.1a).
    More,
}

/// What follows damage a [`MadeReplacement`] prevented (CR 615.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RiderThen {
    /// The effect's controller gains that much life.
    GainLife,
    /// A +1/+1 counter is put on the recipient for each 1 damage prevented.
    PutCounters,
    /// That many +1/+1 counters are put on the recipient, also for damage that can't be prevented
    /// (CR 615.12).
    PutThatMany,
}

// fam-replace (appended)
/// Damage that is replaced, or prevented whole, and what happens then
/// ([`Repl::DamageBody`](crate::ability::Repl::DamageBody); CR 614.1a, 614.6, 615.5).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DamageBody {
    /// The damage sources.
    pub sources: crate::filter::Filter,
    /// The objects it would be dealt to, `None` for no object.
    pub objects: Option<crate::filter::Filter>,
    /// The players it would be dealt to, `None` for no player.
    pub players: Option<crate::filter::PlayerSet>,
    /// Combat damage, noncombat damage or both (CR 120.2).
    pub kind: DamageClass,
    /// Which damage of these it applies to, of one source to one recipient.
    pub when: BodyWhen,
    /// The damage is prevented (CR 615.1), all of it but for a [`BodyAct::PreventSome`]; otherwise
    /// something else happens instead (CR 614.6).
    pub prevents: bool,
    /// What happens, in printed order.
    pub steps: Vec<BodyStep>,
}

/// A fact of the damage itself that a [`DamageBody`] asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BodyWhen {
    /// None: any damage.
    Always,
    /// That much damage or more.
    AtLeast(u8),
    /// That much damage or less.
    AtMost(u8),
    /// Damage to an object by another one that shares a colour with it (CR 105.2).
    SharesColour,
    /// Less damage than the number its [`BodyAct::SetTo`] makes of it.
    BelowSet,
}

/// One step of a [`DamageBody`], done `times` times the damage plus `fixed`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BodyStep {
    /// What is done.
    pub act: BodyAct,
    /// How many for each 1 damage.
    pub times: u8,
    /// How many whatever the damage.
    pub fixed: u8,
    /// It counts the damage prevented, not the damage there was (CR 615.12).
    pub prevented: bool,
}

/// What a [`BodyStep`] does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BodyAct {
    /// The controller puts counters on this permanent (CR 122.1).
    Put(crate::effect::Counter, BodyOn),
    /// Counters are removed from it.
    Remove(crate::effect::Counter, BodyOn),
    /// The player mills cards (CR 701.17a).
    Mill(BodyOn),
    /// Cards from the top of the player's library are exiled.
    ExileTop(BodyOn),
    /// The controller creates this token, the face's `count` 1 (CR 111.2).
    Tokens(Box<crate::tokens::CreateTokens>),
    /// The controller draws cards (CR 121.1).
    Draw,
    /// The controller gains life (CR 119.3).
    GainLife,
    /// That much damage plus the number is dealt (CR 614.1a).
    More(BodyNumber),
    /// The number of the damage is prevented, the rest is dealt (CR 615.1).
    PreventSome(BodyNumber),
    /// The damage becomes the step's fixed number (CR 614.1a).
    Set,
    /// What the damage would be dealt to is shuffled into its owner's library (CR 701.24).
    ShuffleIn,
    /// The damage is dealt, and what was marked on the object before is removed (CR 120.6).
    Heal,
    /// The controller of the damage's source draws cards (CR 121.1).
    DealerDraws,
    // fam-replace (appended)
    /// The controller follows this text right after the damage of that time, whose amount is its event's
    /// (CR 615.5): it may ask a player and read what it did. The step is the only one of its body.
    Run(Box<crate::effect::Body>),
    /// What the damage would be dealt to is destroyed (CR 701.8a).
    Destroy,
    /// The damage becomes the number (CR 614.1a).
    SetTo(BodyNumber),
}

/// A number read as the damage would be dealt (CR 614.6, 615.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BodyNumber {
    /// The counters of a kind on the permanent the replacement belongs to (CR 122.1).
    Counters(crate::effect::Counter),
    /// The power of that permanent (CR 208.1).
    Power,
    /// The creatures its controller controls (CR 109.2).
    Creatures,
}

/// Whom or what a [`BodyAct`] is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BodyOn {
    /// The controller of the replacement.
    You,
    /// What the damage would be dealt to.
    Affected,
    /// The permanent the replacement belongs to.
    Source,
}
