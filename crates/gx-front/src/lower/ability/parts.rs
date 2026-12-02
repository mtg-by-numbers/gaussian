//! Multi-effect operation expansion (`DealDamageParts`, multi-recipe
//! `CreateTokens`, and `ObjectSet::Union`) for [`super`].

use super::*;

fn deal_damage_parts(a: &Value) -> Result<Vec<Effect>, Refusal> {
    if obj_ref(field(a, "source"))? != ObjRef::Source || is_false(a.get("preventable")) {
        return Err(shape("damage source"));
    }
    let parts = field(a, "parts").arr().unwrap_or(&[]);
    if parts.is_empty() {
        return Err(shape("damage parts"));
    }
    parts
        .iter()
        .map(|p| {
            Ok(Effect::Damage {
                to: recipient(field(p, "recipients"))?,
                amount: number(field(p, "amount"))?,
            })
        })
        .collect()
}

/// One `Operation` as one or more IR effects (multi-recipe `CreateTokens`,
/// `DealDamageParts`, `Keyword`, and `ObjectSet::Union` expand into one effect
/// per entry).
pub fn effects_of(op: &Value) -> Result<Vec<Effect>, Refusal> {
    match kind(op) {
        Some("CreateTokens") => super::super::tokens::effects(args(op)),
        Some("DealDamageParts") => deal_damage_parts(args(op)),
        Some("Keyword") => super::super::tokens::keyword_actions(args(op)),
        _ => unions::expand(op),
    }
}
