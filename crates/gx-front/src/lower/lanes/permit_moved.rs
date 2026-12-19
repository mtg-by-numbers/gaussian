//! `gx-front::lower::lanes::permit_moved`: a play permission over the card an
//! earlier instruction just milled (CR 305.1, 601.3, 611.2a, 701.17a).
//!
//! "Mill a card. You may play that card this turn." is two instructions of the
//! release: a `Mill` of the controller (result `r`), then a
//! `CreateContinuousEffect` over the controller whose one change is a
//! `PlayPermission` for `One(Result { index 0, After, r })`, `filter` `Any`,
//! `duration` `EndOfTurn`. The parser names the card's origin `Exile` (the
//! permission names no zone; the card lies in a graveyard), so the lane takes
//! `Exile` or `Graveyard` there. It lowers to [`Effect::MayPlayThisTurn`] over
//! `ObjSet::Moved(i)`, `i` the mill's effect index: the mill is the body's first
//! instruction, so no earlier instruction shifts the index. `Either` lets the
//! card be cast or played as a land; `CastSpell` only cast.
//!
//! Every other shape keeps today's refusal: the mill is not the first
//! instruction, the cards are not that mill's result, the controller is not the
//! one who milled, or the permission has a term, a filter, another duration or
//! a fully live evaluation.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{Swap, body_map_with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
use crate::lower::{args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjSet;

/// The parser kinds this lane lowers (joined to `lower::lowered`): none of its
/// own; the permission is a shape of kinds the shared lowering reads.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the `ability` hook rewrites the pair, the `effect` hook
/// lowers the rewritten instruction.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    ..Hooks::NONE
};

/// The lane's own operation kind a rewritten permission carries.
const OP: &str = "MayPlayMoved";

/// An ability whose body holds the pair, lowered from a copy with the
/// permission rewritten.
fn ability(a: &Value) -> Answer<Ability> {
    match body_map_with(a, &rewrite) {
        Ok(Some(copy)) => Some(lower_ability(&copy)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// The body with its permission after a first-instruction mill rewritten;
/// `lead` effects stand before the body's own (an intervening if).
fn rewrite(ins: &[Value], lead: usize) -> Swap<Vec<Value>> {
    let [mill, perm, ..] = ins else {
        return Ok(None);
    };
    let Some(r) = result_of_mill(mill) else {
        return Ok(None);
    };
    let Some(cast_only) = permission(perm, r) else {
        return Ok(None);
    };
    let Ok(effect) = i64::try_from(lead) else {
        return Err(shape("permission over a milled card"));
    };
    let obj = |m: Vec<(&str, Value)>| Value::Obj(m.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    let new = obj(vec![
        ("kind", Value::Str("Effect".into())),
        (
            "args",
            obj(vec![
                ("result", Value::Int(4_294_967_295)),
                (
                    "operation",
                    obj(vec![
                        ("kind", Value::Str(OP.into())),
                        (
                            "args",
                            obj(vec![
                                ("effect", Value::Int(effect)),
                                ("cast_only", Value::Bool(cast_only)),
                            ]),
                        ),
                    ]),
                ),
            ]),
        ),
    ]);
    let mut out = ins.to_vec();
    out[1] = new;
    Ok(Some(out))
}

/// The result id of `inst` when it is a mill of the controller.
fn result_of_mill(inst: &Value) -> Option<i64> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = a.get("operation").filter(|o| kind(o) == Some("Mill"))?;
    let who = args(op).get("players")?;
    (kind(who) == Some("One") && kind(args(who)) == Some("AbilityController"))
        .then(|| a.get("result").and_then(Value::int))
        .flatten()
}

/// Whether `inst` is the permission to play the card of result `r` this turn,
/// and if so whether it is cast only (CR 601.3, 305.1).
fn permission(inst: &Value, r: i64) -> Option<bool> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let op = args(inst).get("operation").filter(|o| kind(o) == Some("CreateContinuousEffect"))?;
    let a = args(op);
    // The one milled card, named as a snapshot or live (CR 611.2c): the same card.
    if a.get("duration").and_then(Value::str) != Some("EndOfTurn")
        || kind(a.get("source").unwrap_or(&Value::Null)) != Some("Source")
        || !matches!(
            a.get("evaluation").and_then(Value::str),
            Some("Snapshot" | "LiveObjects")
        )
    {
        return None;
    }
    let who = a.get("affected")?.get("Players")?;
    if kind(who) != Some("One") || kind(args(who)) != Some("AbilityController") {
        return None;
    }
    let [change] = a.get("changes").and_then(Value::arr)? else {
        return None;
    };
    let p = match args(change).obj()? {
        [(k, p)] if kind(change) == Some("PlayerRule") && k == "PlayPermission" => p,
        _ => return None,
    };
    if !crate::lower::play::bare(p)
        || crate::lower::statics::check_keys(p, &["action", "cards", "filter", "origins"]).is_err()
        || kind(p.get("filter")?) != Some("Any")
        || !matches!(
            p.get("origins").and_then(Value::arr),
            Some([Value::Str(z)]) if z == "Exile" || z == "Graveyard"
        )
    {
        return None;
    }
    let cards = p.get("cards")?;
    let res = args(args(cards));
    if kind(cards) != Some("One")
        || kind(args(cards)) != Some("Result")
        || res.get("phase").and_then(Value::str) != Some("After")
        || res.get("index").and_then(Value::int) != Some(0)
        || res.get("result").and_then(Value::int) != Some(r)
    {
        return None;
    }
    match p.get("action").and_then(Value::str)? {
        "Either" => Some(false),
        "CastSpell" => Some(true),
        _ => None,
    }
}

/// The rewritten instruction as an effect.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != OP {
        return None;
    }
    let i = a.get("effect").and_then(Value::int).and_then(|i| u8::try_from(i).ok());
    let Some(i) = i else {
        return Some(Err(shape("permission over a milled card")));
    };
    let cast_only = matches!(a.get("cast_only"), Some(Value::Bool(true)));
    Some(Ok(Effect::MayPlayThisTurn(ObjSet::Moved(i), cast_only)))
}
