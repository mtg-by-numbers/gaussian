//! Multi-effect operation expansion (a `DealDamage` of several parts,
//! multi-recipe `CreateTokens`, and `ObjectSet::Union`) for [`super`].

use super::*;

/// A `DealDamage` with `additional` parts (until schema 238,
/// `DealDamageParts`): its own recipients and amount are the first part.
/// A rider on any part is no shape this reads.
fn deal_damage_parts(a: &Value) -> Result<Vec<Effect>, Refusal> {
    if obj_ref(field(a, "source"))? != ObjRef::Source || is_false(a.get("preventable")) {
        return Err(shape("damage source"));
    }
    // Schema 235 lists every part under `parts`.
    let (first, rest) = match a.get("parts") {
        Some(parts) => (None, parts.arr().unwrap_or(&[])),
        None => (Some(a), field(a, "additional").arr().unwrap_or(&[])),
    };
    let parts = first.into_iter().chain(rest);
    if parts.clone().next().is_none() || parts.clone().any(|p| !null(p.get("rider"))) {
        return Err(shape("damage parts"));
    }
    // A part dealing damage to a union ("3 damage to each of up to two other
    // targets") deals it to every arm; then every part is one simultaneous
    // batch, like a union's arms (CR 608.2f). Without a union each part stays
    // its own effect.
    let union = parts
        .clone()
        .any(|p| kind(field(p, "recipients")) == Some("Union"));
    let mut out = Vec::new();
    for p in parts {
        let amount = number(field(p, "amount"))?;
        let r = field(p, "recipients");
        let tos = if union {
            unions::expand_recipients(r)?
        } else {
            vec![recipient(r)?]
        };
        out.extend(tos.into_iter().map(|to| Effect::Damage {
            to,
            amount: amount.clone(),
        }));
    }
    Ok(if union { unions::batch(out) } else { out })
}

/// One `Operation` as one or more IR effects (multi-recipe `CreateTokens`,
/// a `DealDamage` of several parts, `Keyword`, and `ObjectSet::Union` expand
/// into one effect per entry).
pub fn effects_of(op: &Value) -> Result<Vec<Effect>, Refusal> {
    match kind(op) {
        Some("CreateTokens") => super::super::tokens::effects(args(op)),
        Some("DealDamageParts") => deal_damage_parts(args(op)),
        Some("DealDamage") if !empty(args(op).get("additional")) => deal_damage_parts(args(op)),
        Some("Keyword") => super::super::tokens::keyword_actions(args(op)),
        _ => unions::expand(op),
    }
}
