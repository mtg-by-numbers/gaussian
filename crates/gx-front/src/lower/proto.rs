//! `gx-front::lower::proto`: Prototype card lowering (CR 719.1, 719.2, 719.5).
//!
//! A Prototype face carries its normal printed mana cost and power/toughness
//! on its `characteristics`, and one top-level `Ability::Prototype` node
//! (optionally wrapped in `WithPresentation`) holding its alternative mana
//! cost, power and toughness. Lowering keeps the normal characteristics on the
//! `Card`, lowers the `Prototype` node to `Ability::Prototype`, and requires a
//! prototype-layout face to have a creature type and exactly one
//! `Ability::Prototype`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, ability, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::filter::CardType;

/// Returns the `Prototype` node's `args` if `a` (through any `WithPresentation`
/// wrapper) is an `Ability::Prototype` node.
pub(crate) fn unwrap_prototype(mut a: &Value) -> Option<&Value> {
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    (kind(a) == Some("Prototype")).then(|| args(a))
}

/// Whether `card_json` has the Creature card type and exactly one top-level
/// `Ability::Prototype` node (CR 719.1).
pub(crate) fn is_prototype_face(card_json: &Value) -> bool {
    let has_creature = card_json
        .get("characteristics")
        .and_then(|ch| ch.get("card_types"))
        .and_then(Value::arr)
        .is_some_and(|ts| ts.iter().any(|t| t.str() == Some("Creature")));
    if !has_creature {
        return false;
    }
    let proto_count = card_json
        .get("abilities")
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .filter(|a| unwrap_prototype(a).is_some())
        .count();
    proto_count == 1
}

/// Verifies a lowered prototype-layout card has a creature type and exactly one
/// `Ability::Prototype` (CR 719.1, 719.2).
pub(crate) fn check_lowered(card: &Card) -> Result<(), Refusal> {
    let count = card
        .abilities
        .iter()
        .filter(|a| matches!(a, Ability::Prototype { .. }))
        .count();
    if count == 1 && card.is(CardType::Creature) {
        Ok(())
    } else {
        Err("Layout::prototype".into())
    }
}

/// Lowers one `Ability::Prototype` node's `args` (`{ mana, power, toughness }`)
/// to `Ability::Prototype` (CR 719.1, 719.2).
pub fn ability(x: &Value) -> Result<Ability, Refusal> {
    let mana = x
        .get("mana")
        .filter(|v| v.arr().is_some_and(|a| !a.is_empty()))
        .ok_or_else(|| "engine:prototype cost".to_owned())?;
    let cost = ability::mana_cost(mana).map_err(|_| "engine:prototype cost".to_owned())?;
    if cost.x > 0 {
        return Err("engine:prototype cost".into());
    }
    let num = |k: &str| {
        x.get(k)
            .and_then(Value::int)
            .and_then(|v| i16::try_from(v).ok())
    };
    let power = num("power").ok_or_else(|| shape("prototype power"))?;
    let toughness = num("toughness").ok_or_else(|| shape("prototype toughness"))?;
    Ok(Ability::Prototype {
        cost,
        power,
        toughness,
    })
}
