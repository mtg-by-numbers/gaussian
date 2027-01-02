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
    let parts = std::iter::once(a).chain(field(a, "additional").arr().unwrap_or(&[]));
    if parts.clone().any(|p| !null(p.get("rider"))) {
        return Err(shape("damage parts"));
    }
    // Each part is its own act and all the acts are one batch (CR 608.2f,
    // 120.3): a part dealing damage to a union ("3 damage to each of up to two
    // other targets") deals it to every arm, and an object two parts name is
    // dealt damage by both (CR 608.2c).
    let acts = parts
        .map(|p| {
            let amount = number(field(p, "amount"))?;
            let r = field(p, "recipients");
            let tos = if kind(r) == Some("Union") {
                unions::expand_recipients(r)?
            } else {
                vec![recipient(r)?]
            };
            Ok(tos
                .into_iter()
                .map(|to| Effect::Damage {
                    to,
                    amount: amount.clone(),
                })
                .collect())
        })
        .collect::<Result<Vec<Vec<Effect>>, Refusal>>()?;
    Ok(unions::acts(acts))
}

/// One `Operation` as one or more IR effects (multi-recipe `CreateTokens`,
/// a `DealDamage` of several parts, `Keyword`, and `ObjectSet::Union` expand
/// into one effect per entry), or the loop of an operation each player of a set does on their
/// own (`super::players::by_each`).
pub fn effects_of(op: &Value) -> Result<Vec<Effect>, Refusal> {
    if let Some(r) = super::super::players::by_each(op) {
        return r;
    }
    if let Some(r) = super::beneath(op) {
        return r;
    }
    if let Some(r) = super::super::keyword_act::operation(op) {
        return r;
    }
    match kind(op) {
        Some("CreateTokens") if kind(field(args(op), "players")) == Some("Union") => {
            unions::tokens_for_each(args(op))
        }
        Some("CreateTokens") if unions::all_but_one(field(args(op), "players")) => {
            unions::tokens_but_for(args(op))
        }
        Some("CreateTokens") => super::super::tokens::effects(args(op)),
        // Written by `players::took` only: the looped player is kept for a later loop.
        Some("KeepPlayer") => {
            super::super::filter::player_ref(args(op)).map(|p| vec![Effect::KeepPlayer(p)])
        }
        Some("DealDamage") if !empty(args(op).get("additional")) => deal_damage_parts(args(op)),
        // "Whenever A or B this turn": one delayed trigger for each (CR 603.2c, 603.7c).
        Some("CreateTrigger") => match super::super::lanes::sb_delayed::any_of(args(op)) {
            Some(r) => r,
            None => unions::expand(op),
        },
        // Phase out of a union of sets: one act per set, in one batch (CR 702.26a, 608.2f).
        Some("KeywordEach") => super::super::keyword_act::keyword_each(args(op)).map(unions::batch),
        _ => unions::expand(op),
    }
}
