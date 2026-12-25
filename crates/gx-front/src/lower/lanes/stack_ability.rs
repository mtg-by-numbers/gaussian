//! `gx-front::lower::lanes::stack_ability`: abilities on the stack as things an effect
//! names (CR 113.1, 113.7, 115.1, 405.1).
//!
//! | Oracle grammar | IR |
//! |---|---|
//! | `OnStack(Activated)`, `OnStack(Triggered)` | [`Filter::StackAbility`] |
//! | `OnStack(Spell)` | [`Filter::Spell`] |
//! | `AbilityOf(filter)` | [`Filter::AbilityOf`] |
//! | target kind `Ability` in the stack | [`Filter::StackAbility`] of any sort, and the filter ([`ability`]) |
//! | target kind `Any` in the stack | the filter alone: a spell or an ability |
//! | target kind `Any` in the stack and on the battlefield | one target of either zone |
//!
//! Every other trait of an object on the stack (one target, loyalty, a mana ability) keeps
//! its refusal by name, `StackTrait::<name>`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, filter, kind};
use gx_ir::filter::{Filter, StackAbility};

/// The parser kinds this lane lowers.
pub const KINDS: &[&str] = &[
    "ObjectFilter::OnStack",
    "ObjectFilter::AbilityOf",
    "ObjectKind::Ability",
    "ObjectKind::Any",
    "StackTrait::Activated",
    "StackTrait::Triggered",
    "StackTrait::Spell",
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
            other => Err(format!("StackTrait::{}", other.unwrap_or("?"))),
        }),
        "AbilityOf" => Some(filter::filter(args(v)).map(|f| Filter::AbilityOf(Box::new(f)))),
        _ => None,
    }
}

/// A target or a set that names abilities, and `f` of each (CR 113.1c): a spell is
/// never one of them.
pub fn ability(f: Filter) -> Filter {
    // Scoped wrong lowering (CR 112.1, 113.1): the word takes a spell too.
    if crate::toggle::on("ability-word-takes-spells") {
        return f;
    }
    filter::and(Filter::StackAbility(StackAbility::Any), f)
}
