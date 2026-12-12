//! `gx-front::lower::mana::chosen`: mana that pays only for creature spells of the creature type its
//! source chose as it entered (CR 106.6, 205.3m, 607.2d), and for some cards the abilities of
//! creatures of that type too. Design: [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{args, kind, shape};
use super::{Refusal, field, mana_of};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::mana::{ChosenUse, ManaMore, Use};

/// Whether `f` is "a creature of the chosen creature type", `AllOf[CardType Creature, Chosen
/// CreatureType]` in either order.
fn creature_of_chosen(f: &Value) -> bool {
    let Some([a, b]) = (kind(f) == Some("AllOf")).then(|| args(f).arr()).flatten() else {
        return false;
    };
    let creature = |x: &Value| kind(x) == Some("CardType") && args(x).str() == Some("Creature");
    let chosen = |x: &Value| kind(x) == Some("Chosen") && args(x).str() == Some("CreatureType");
    (creature(a) && chosen(b)) || (creature(b) && chosen(a))
}

/// The filter a clause `c` names, with its use (`CastSpell` or `ActivateAbility`), when that is
/// a creature of the chosen type.
fn chosen_clause(c: &Value) -> Option<(&'static str, &Value)> {
    let spell = c.get("CastSpell").filter(|f| creature_of_chosen(f));
    let source = c
        .get("ActivateAbility")
        .map(|a| field(a, "sources"))
        .filter(|f| creature_of_chosen(f));
    spell
        .map(|f| ("spell", f))
        .or(source.map(|f| ("ability", f)))
}

/// The effect of an `AddMana` with arguments `a` and restriction `r` when `r` names the creature
/// type its source chose, else `None`. A creature spell of the type alone, or beside an ability of
/// a creature of the type on the battlefield, is the one shape; any other refuses by name.
pub(super) fn lower(a: &Value, r: &Value) -> Option<Result<Effect, Refusal>> {
    let clauses = match r.get("Either").and_then(Value::arr) {
        Some(cs) => cs,
        None => std::slice::from_ref(r),
    };
    if !clauses.iter().any(|c| chosen_clause(c).is_some()) {
        return None;
    }
    Some(build(a, clauses))
}

fn build(a: &Value, clauses: &[Value]) -> Result<Effect, Refusal> {
    let refuse = || shape("mana restriction chosen type");
    let (mut spell, mut ability) = (false, false);
    for c in clauses {
        match chosen_clause(c).ok_or_else(refuse)? {
            ("spell", _) if !spell => spell = true,
            ("ability", _) if !ability => ability = true,
            _ => return Err(refuse()),
        }
        // A source in any zone (a creature card in a hand) is not modelled: refuse it.
        if let Some(x) = c.get("ActivateAbility")
            && !matches!(field(x, "permanents_only"), Value::Bool(true))
        {
            return Err(shape("mana restriction chosen type zone"));
        }
    }
    // The abilities of the creatures go with the creature spells, never alone.
    if !spell {
        return Err(refuse());
    }
    let (of, ability) = if ability {
        (ChosenUse::SpellOrAbility, Use::Creature)
    } else {
        (ChosenUse::Spell, Use::None)
    };
    Ok(Effect::AddManaMore(Box::new(ManaMore {
        mana: mana_of(field(a, "mana"))?,
        spell: Use::Creature,
        ability,
        spell_subtype: None,
        ability_subtype: None,
        ability_any_zone: false,
        prohibition: false,
        of_chosen: Some(of),
    })))
}
