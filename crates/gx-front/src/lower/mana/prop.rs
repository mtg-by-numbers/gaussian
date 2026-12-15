//! `gx-front::lower::mana::prop`: mana spent only to cast a colorless, multicolored or devoid spell
//! (CR 106.6, 105.2, 702.114), `ManaMore::spell_prop`; a legendary spell (CR 205.4) is not built.
//! Design: [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::kind;
use super::{field, mana_of};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::Filter;
use gx_ir::keyword::Keyword;
use gx_ir::mana::{ManaMore, SpellProp, Use};

/// The property a `CastSpell` filter `f` names, or `None` for any other filter.
fn property(f: &Value) -> Option<SpellProp> {
    if !matches!(kind(f), Some("Colorless" | "HasKeyword" | "Property")) {
        return None;
    }
    match super::super::filter::filter(f).ok()? {
        Filter::Colourless => Some(SpellProp::Colourless),
        Filter::Multicoloured => Some(SpellProp::Multicoloured),
        Filter::Keyword(Keyword::Devoid) => Some(SpellProp::Devoid),
        _ => None,
    }
}

/// The effect of an `AddMana` `a` whose restriction `r` is a lone `CastSpell` of a property.
pub(super) fn lower(a: &Value, r: &Value) -> Option<Result<Effect, super::Refusal>> {
    let prop = property(r.get("CastSpell")?)?;
    Some(mana_of(field(a, "mana")).map(|mana| {
        Effect::AddManaMore(Box::new(ManaMore {
            mana,
            spell: Use::Any,
            ability: Use::None,
            spell_subtype: None,
            ability_subtype: None,
            ability_any_zone: false,
            prohibition: false,
            of_chosen: None,
            spell_prop: Some(prop),
        }))
    }))
}
