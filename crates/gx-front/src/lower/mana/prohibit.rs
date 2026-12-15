//! `gx-front::lower::mana::prohibit`: mana that can't be spent to cast some spells (CR 106.6,
//! 118.12). Design: [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{args, kind, shape};
use super::{Refusal, card_type, field, mana_of};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::mana::{ManaMore, Use};

/// The effect of an `AddMana` with arguments `a` whose restriction `r` is `Not`: a prohibition
/// of casting the spells that are not of one card type ("can't be spent to cast a nonartifact
/// spell") is mana that pays spells of that type and every ability and cost (CR 106.6, 118.12).
/// It is not "only that type": a ward or another cost an instruction asks for is paid too.
/// Any other prohibition keeps `shape:mana restriction not`.
pub(super) fn lower(a: &Value, r: &Value) -> Result<Effect, Refusal> {
    let refuse = || shape("mana restriction not");
    // The spells it may not pay are the ones outside `ty`: `Not(CardType ty)`.
    let barred = r
        .get("Not")
        .and_then(|c| c.get("CastSpell"))
        .ok_or_else(refuse)?;
    if kind(barred) != Some("Not") || kind(args(barred)) != Some("CardType") {
        return Err(refuse());
    }
    let spell = args(args(barred))
        .str()
        .and_then(card_type)
        .ok_or_else(refuse)?;
    Ok(Effect::AddManaMore(Box::new(ManaMore {
        mana: mana_of(field(a, "mana"))?,
        spell,
        ability: Use::Any,
        spell_subtype: None,
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: true,
        of_chosen: None,
        spell_prop: None,
    })))
}
