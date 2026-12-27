//! `gx-front::lower::play`: oracle-grammar `Operation::PlayCards` lowered to
//! `gx-ir::play::PlayCards` (CR 608.2g, 118.9).
//!
//! Lowered: casting spells from a card set without paying their mana costs
//! (`action: CastSpell`, `actor: One(AbilityController)`, terms of `cost: Free`
//! and `into_exile: false` alone, `count: Exactly(Constant 1)` or `AnyNumber`
//! ([`ANY`]: one at a time, the caster's choice each time, CR 608.2g, 107.1c), `cards`
//! lowered by [`super::filter::set`] and, when a zone's cards, a hand's); and
//! playing the one card a hideaway hid (`action: Either`, [`hidden`]). Any
//! other arrangement refuses by shape.
//!
//! Schema 239 folded `PlayWith` into `PlayCards` and the `PlayPermissionWith`
//! rules into `PlayPermission`: [`plain_terms`] and [`bare`] answer for the
//! shapes that were the plain operation and the bare rule, so what read those
//! reads the same cards.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::{ObjSet, Zone};
use gx_ir::play::PlayCards;

/// `PlayCards::count` for "any number of" them (CR 107.1c, 608.2g); the
/// compiler casts them with `CAST`'s any-number flag.
pub const ANY: u8 = u8::MAX;

/// The `cost` and `into_exile` of a `PlayCards` `a` whose `terms` name
/// nothing else and that has no `group`: every other term at its default
/// (null, false or empty). `None` is the operation that was `PlayWith`.
pub(crate) fn plain_terms(a: &Value) -> Option<(&Value, &Value)> {
    let terms = a.get("terms")?.obj()?;
    let inert = |v: &Value| {
        v.is_null() || matches!(v, Value::Bool(false)) || v.arr().is_some_and(<[_]>::is_empty)
    };
    let plain = null(a.get("group"))
        && terms
            .iter()
            .all(|(k, v)| k == "cost" || k == "into_exile" || inert(v));
    let get = |k: &str| terms.iter().find(|(n, _)| n == k).map(|(_, v)| v);
    plain.then(|| get("cost").zip(get("into_exile")))?
}

/// Credits every term of the `PlayCards` `a` once a lowering took its
/// [`plain_terms`]: `cost` and `into_exile` the caller tested, each other term
/// held at its default (no flash permission, no look, CR 608.2g).
pub(crate) fn read_terms(a: &Value) {
    for (_, t) in a.get("terms").and_then(Value::obj).unwrap_or(&[]) {
        crate::fields::read(t);
    }
}

/// Whether the `PlayerRule::PlayPermission` payload `p` carries no terms, no
/// cast effects and no counter payment: the rule that was the bare
/// `PlayPermission`.
pub(crate) fn bare(p: &Value) -> bool {
    ["terms", "cast_effects", "counter_payment"]
        .iter()
        .all(|k| null(p.get(k)))
}

/// Whether `PlayCards` `a` is the free play of the one card exiled with the source (CR 702.75a,
/// 607.2a, 305.3): the card a hideaway hid, a land or a spell.
pub(super) fn hidden(a: &Value) -> bool {
    let at = |k: &str| a.get(k).unwrap_or(&Value::Null);
    let (actor, cards) = (at("actor"), at("cards"));
    let q = args(args(cards));
    let one = at("count").get("Exactly");
    let free = |(cost, exile): (&Value, &Value)| {
        cost.str() == Some("Free") && exile == &Value::Bool(false)
    };
    plain_terms(a).is_some_and(free)
        && kind(actor) == Some("One")
        && kind(args(actor)) == Some("AbilityController")
        && one.is_some_and(|c| kind(c) == Some("Constant") && args(c).int() == Some(1))
        && kind(cards) == Some("One")
        && kind(args(cards)) == Some("Query")
        && q.get("index").and_then(Value::int) == Some(0)
        && q.get("objects").is_some_and(super::filter::is_linked)
}

/// Whether the cast of `PlayCards` `a` is free (CR 118.9), else at its cost; any other term is
/// refused.
pub(super) fn free(a: &Value) -> Result<bool, Refusal> {
    let Some((cost, into_exile)) = plain_terms(a) else {
        return Err(shape("play cards terms"));
    };
    let free = match cost.str() {
        Some("Free") => true,
        Some("Normal") => false,
        _ => return Err(shape("play cards cost")),
    };
    if !matches!(into_exile, Value::Bool(false)) {
        return Err(shape("play cards into exile"));
    }
    Ok(free)
}

/// Lowers the arguments of one `Operation::PlayCards` (CR 608.2g, 118.9).
pub fn effect(a: &Value) -> Result<Effect, Refusal> {
    match a.get("action").and_then(Value::str) {
        Some("CastSpell") => {}
        Some("Either") if hidden(a) => {
            read_terms(a);
            return Ok(Effect::PlayHidden { link: 0 });
        }
        _ => return Err(shape("play cards action")),
    }
    let actor = a.get("actor").unwrap_or(&Value::Null);
    if kind(actor) != Some("One") || kind(args(actor)) != Some("AbilityController") {
        return Err(shape("play cards actor"));
    }
    let free = free(a)?;
    let count = a.get("count").unwrap_or(&Value::Null);
    let any = count.str() == Some("AnyNumber");
    let up_to_one = count
        .get("UpTo")
        .is_some_and(|v| kind(v) == Some("Constant") && args(v).int() == Some(1));
    if !any && !up_to_one && (count.is_null() || super::ability::count_one(count).ok() != Some(1)) {
        return Err(shape("play cards count"));
    }
    let set = super::filter::set(a.get("cards").unwrap_or(&Value::Null))?;
    if !free && !matches!(&set, ObjSet::Moved(_) | ObjSet::MovedWhere(..)) {
        return Err(shape("play cards cost"));
    }
    // Of a zone's cards, only a hand's: the one zone this cast is proven on.
    // Until schema 238 the release wrote a free cast from a graveyard or the
    // command zone as `PlayWith`, which nothing lowered; they stay refused
    // until a scenario proves each (the command zone's set names no owner,
    // CR 903.3).
    if matches!(&set, ObjSet::Zone { zone, .. } if *zone != Zone::Hand) {
        return Err(shape("play cards zone"));
    }
    read_terms(a);
    let eff = Effect::PlayCards(Box::new(PlayCards {
        set,
        free,
        count: if any { ANY } else { 1 },
    }));
    Ok(if up_to_one {
        Effect::May(vec![eff])
    } else {
        eff
    })
}

/// Whether the ability value `a` holds a `PlayCards` of "any number of" cards
/// and every `Count::AnyNumber` in it is such a count, the position [`effect`]
/// lowers (CR 608.2g, 107.1c). Any other "any number of" in the same ability
/// keeps the count's refusal.
pub(crate) fn any_count_only(a: &Value) -> bool {
    let (all, play) = any_counts(a);
    play > 0 && all == play
}

/// How many `"AnyNumber"` values `v` holds, and how many are a `PlayCards` count.
fn any_counts(v: &Value) -> (usize, usize) {
    match v {
        Value::Str(s) => (usize::from(s == "AnyNumber"), 0),
        Value::Arr(items) => items
            .iter()
            .map(any_counts)
            .fold((0, 0), |(a, p), (x, y)| (a + x, p + y)),
        Value::Obj(entries) => {
            let (all, play) = entries
                .iter()
                .map(|(_, x)| any_counts(x))
                .fold((0, 0), |(a, p), (x, y)| (a + x, p + y));
            let own = kind(v) == Some("PlayCards")
                && args(v).get("count").and_then(Value::str) == Some("AnyNumber");
            (all, play + usize::from(own))
        }
        _ => (0, 0),
    }
}
