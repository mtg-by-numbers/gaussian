//! `gx-front::lower::play`: oracle-grammar `Operation::PlayCards` lowered to
//! `gx-ir::play::PlayCards` (CR 608.2g, 118.9).
//!
//! Lowered: casting spells from a card set without paying their mana costs
//! (`action: CastSpell`, `actor: One(AbilityController)`, terms of `cost: Free`
//! and `into_exile` alone, `count: Exactly(Constant 1)` or `AnyNumber`
//! ([`ANY`]: one at a time, the caster's choice each time, CR 608.2g, 107.1c), `cards`
//! lowered by [`super::filter::set`], narrowed by the term `cast_filter`); and
//! playing the one card a hideaway hid (`action: Either`, [`hidden`]). Any
//! other arrangement refuses by shape.
//!
//! Schema 239 folded `PlayWith` into `PlayCards` and the `PlayPermissionWith`
//! rules into `PlayPermission`: [`plain_terms`] and [`bare`] answer for the
//! shapes that were the plain operation and the bare rule, so what read those
//! reads the same cards.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::and;
use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet, Relation, Zone};
use gx_ir::play::PlayCards;

/// `PlayCards::count` for "any number of" them (CR 107.1c, 608.2g); the
/// compiler casts them with `CAST`'s any-number flag.
pub const ANY: u8 = u8::MAX;

/// The `cost` and `into_exile` of a `PlayCards` `a` whose `terms` name
/// nothing else and that has no `group`: every other term at its default
/// (null, false or empty). `None` is the operation that was `PlayWith`.
pub(crate) fn plain_terms(a: &Value) -> Option<(&Value, &Value)> {
    terms_beside(a, None)
}

/// [`plain_terms`] of an operation that may have the term `beside` too.
fn terms_beside<'a>(a: &'a Value, beside: Option<&str>) -> Option<(&'a Value, &'a Value)> {
    let terms = a.get("terms")?.obj()?;
    let inert = |v: &Value| {
        v.is_null() || matches!(v, Value::Bool(false)) || v.arr().is_some_and(<[_]>::is_empty)
    };
    let plain = null(a.get("group"))
        && terms
            .iter()
            .all(|(k, v)| k == "cost" || k == "into_exile" || Some(&**k) == beside || inert(v));
    let get = |k: &str| terms.iter().find(|(n, _)| n == k).map(|(_, v)| v);
    plain.then(|| get("cost").zip(get("into_exile")))?
}

/// Credits every term of the `PlayCards` `a` once a lowering took its
/// [`plain_terms`]: `cost` and `into_exile` the caller tested, each other term
/// held at its default (no flash permission, no look, CR 608.2g).
pub(crate) fn read_terms(a: &Value) {
    let terms = a.get("terms").unwrap_or(&Value::Null);
    for (k, _) in terms.obj().unwrap_or(&[]) {
        // A lane may hand over a rewritten copy: `get` credits the member of the original.
        let _ = terms.get(k);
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

/// Whether the cast of `PlayCards` `a` is free (CR 118.9), else at its cost, and whether the spell
/// is exiled instead of being put into a graveyard (CR 614.1a); any other term is refused.
pub(super) fn terms(a: &Value) -> Result<(bool, bool), Refusal> {
    priced(plain_terms(a))
}

/// [`terms`] of the `cost` and `into_exile` of `plain`.
fn priced(plain: Option<(&Value, &Value)>) -> Result<(bool, bool), Refusal> {
    let Some((cost, into_exile)) = plain else {
        return Err(shape("play cards terms"));
    };
    let free = match cost.str() {
        Some("Free") => true,
        Some("Normal") => false,
        _ => return Err(shape("play cards cost")),
    };
    match into_exile {
        Value::Bool(exiled) => Ok((free, *exiled)),
        _ => Err(shape("play cards into exile")),
    }
}

/// The cards of `set` whose spell passes `f`: a permission that names a kind of spell is a test of
/// the cards it may be cast from, which the compiler asks of the face cast (CR 601.3e).
fn whose_spell(set: ObjSet, f: Filter) -> Result<ObjSet, Refusal> {
    Ok(match set {
        ObjSet::Zone {
            zone,
            players,
            filter,
        } => ObjSet::Zone {
            zone,
            players,
            filter: and(filter, f),
        },
        ObjSet::Moved(k) => ObjSet::MovedWhere(k, Box::new(f)),
        ObjSet::MovedWhere(k, g) => ObjSet::MovedWhere(k, Box::new(and(*g, f))),
        _ => return Err(shape("play cards terms")),
    })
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
    let (free, into_exile) = priced(terms_beside(a, Some("cast_filter")))?;
    let count = a.get("count").unwrap_or(&Value::Null);
    let any = count.str() == Some("AnyNumber");
    let up_to = count
        .get("UpTo")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int().filter(|n| (1..=4).contains(n)));
    if !any
        && up_to.is_none()
        && (count.is_null() || super::ability::count_one(count).ok() != Some(1))
    {
        return Err(shape("play cards count"));
    }
    let set = super::filter::set(a.get("cards").unwrap_or(&Value::Null))?;
    let asked = a.get("terms").and_then(|t| t.get("cast_filter"));
    let set = match asked.filter(|f| !null(Some(f))) {
        Some(f) => whose_spell(set, super::filter::filter(f)?)?,
        None => set,
    };
    let set = match set {
        // CR 903.3: "your commander" in the command zone, whose set names no owner.
        ObjSet::Zone {
            zone: Zone::Command,
            ..
        } => whose_spell(set, Filter::Owner(Relation::You))?,
        set => set,
    };
    read_terms(a);
    let eff = Effect::PlayCards(Box::new(PlayCards {
        set,
        free,
        count: if any { ANY } else { up_to.unwrap_or(1) as u8 },
        into_exile,
    }));
    Ok(if up_to.is_some() {
        Effect::May(vec![eff])
    } else {
        eff
    })
}
