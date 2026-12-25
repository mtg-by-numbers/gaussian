//! `gx-front::lower::lanes::stack_ability`: abilities on the stack as things an effect
//! names (CR 113.1, 113.7, 115.1, 405.1).
//!
//! | Oracle grammar | IR |
//! |---|---|
//! | `OnStack(Activated)`, `OnStack(Triggered)` | [`Filter::StackAbility`] |
//! | `OnStack(Spell)` | [`Filter::Spell`] |
//! | `AbilityOf(filter)` | [`Filter::AbilityOf`] |
//! | `TargetsAny(Objects(set))`, `TargetsAny(Players(set))` | [`Filter::HasTargetMatching`], [`Filter::HasTargetPlayer`] |
//! | `OnStack(SingleTarget)`; beside a `TargetsAny` of a target | [`Filter::SingleTarget`]; [`Filter::OneSameTarget`] ([`only`]) |
//! | target kind `Ability` in the stack | [`Filter::StackAbility`] of any sort, and the filter ([`ability`]) |
//! | target kind `Any` in the stack | the filter alone: a spell or an ability |
//! | target kind `Any` in the stack and on the battlefield | one target of either zone |
//!
//! Every other trait of an object on the stack (loyalty, a mana ability) keeps
//! its refusal by name, `StackTrait::<name>`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, filter, kind, shape};
use gx_ir::filter::{Filter, PlayerRef, PlayerSet, Relation, StackAbility};

/// The parser kinds this lane lowers.
pub const KINDS: &[&str] = &[
    "ObjectFilter::OnStack",
    "ObjectFilter::AbilityOf",
    "ObjectKind::Ability",
    "ObjectKind::Any",
    "StackTrait::Activated",
    "StackTrait::Triggered",
    "StackTrait::Spell",
    "StackTrait::SingleTarget",
    "ObjectFilter::TargetsAny",
];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    filter: Some(stack_filter),
    ..Hooks::NONE
};

/// One `OnStack` or `AbilityOf` filter; `None` for every other kind.
fn stack_filter(v: &Value) -> Answer<Filter> {
    match kind(v)? {
        "OnStack" => Some(match args(v).str() {
            Some("Activated") => Ok(Filter::StackAbility(StackAbility::Activated)),
            Some("Triggered") => Ok(Filter::StackAbility(StackAbility::Triggered)),
            Some("Spell") => Ok(Filter::Spell),
            Some("SingleTarget") => Ok(Filter::SingleTarget),
            other => Err(format!("StackTrait::{}", other.unwrap_or("?"))),
        }),
        "AbilityOf" => Some(filter::filter(args(v)).map(|f| Filter::AbilityOf(Box::new(f)))),
        "TargetsAny" => Some(targets_any(args(v))),
        _ => None,
    }
}

/// "That targets [objects or players]" (CR 115.9b): permanents that pass a filter, this
/// object, or players in a relation to "you".
fn targets_any(v: &Value) -> Result<Filter, Refusal> {
    match kind(v) {
        Some("Objects") => {
            super::sb_trig::target_filter(args(v)).map(|f| Filter::HasTargetMatching(Box::new(f)))
        }
        Some("Players") => match filter::player_set(args(v))? {
            PlayerSet::All => Ok(Filter::HasTargetPlayer(None)),
            PlayerSet::One(PlayerRef::You) => Ok(Filter::HasTargetPlayer(Some(Relation::You))),
            PlayerSet::Opponents(PlayerRef::You) => Ok(Filter::HasTargetPlayer(Some(Relation::Opponent))),
            _ => Err(shape("spell targets players")),
        },
        _ => Err(shape("spell targets")),
    }
}

/// "That targets only a single [object]" (CR 115.9c): the word counts the objects and players
/// a spell targets, where "with a single target" (CR 115.9a) counts its targets.
pub fn only(f: Filter) -> Filter {
    let Filter::AllOf(mut v) = f else { return f };
    let aims = |x: &Filter| matches!(x, Filter::HasTargetMatching(_) | Filter::HasTargetPlayer(_));
    if v.iter().any(aims) {
        for x in &mut v {
            if *x == Filter::SingleTarget {
                *x = Filter::OneSameTarget;
            }
        }
    }
    Filter::AllOf(v)
}

/// A target or a set that names abilities, and `f` of each (CR 113.1c): a spell is
/// never one of them.
pub fn ability(f: Filter) -> Filter {
    // Scoped wrong lowering (CR 112.1, 113.1): the word takes a spell too.
    if crate::toggle::on("ability-word-takes-spells") {
        return Filter::AnyOf(vec![Filter::Spell, f]);
    }
    filter::and(Filter::StackAbility(StackAbility::Any), f)
}
