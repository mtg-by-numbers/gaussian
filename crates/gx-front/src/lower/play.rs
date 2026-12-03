//! `gx-front::lower::play`: oracle-grammar `Operation::PlayCards` lowered to
//! `gx-ir::play::PlayCards` (CR 608.2g, 118.9).
//!
//! Lowered: casting one spell from a card set without paying its mana cost
//! (`action: CastSpell`, `actor: One(AbilityController)`, `cost: Free`,
//! `count: Exactly(Constant 1)`, `into_exile: false`, `cards` lowered by
//! [`super::filter::set`]). Any other arrangement refuses by shape.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::play::PlayCards;

/// Lowers the arguments of one `Operation::PlayCards` (CR 608.2g, 118.9).
pub fn effect(a: &Value) -> Result<Effect, Refusal> {
    if a.get("action").and_then(Value::str) != Some("CastSpell") {
        return Err(shape("play cards action"));
    }
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Err(shape("play cards actor"));
    }
    if a.get("cost").and_then(Value::str) != Some("Free") {
        return Err(shape("play cards cost"));
    }
    if !matches!(a.get("into_exile"), Some(Value::Bool(false))) {
        return Err(shape("play cards into exile"));
    }
    let count = a.get("count").unwrap_or(&Value::Null);
    if count.is_null() || super::ability::count_one(count).ok() != Some(1) {
        return Err(shape("play cards count"));
    }
    let set = super::filter::set(a.get("cards").unwrap_or(&Value::Null))?;
    Ok(Effect::PlayCards(Box::new(PlayCards {
        set,
        free: true,
        count: 1,
    })))
}
