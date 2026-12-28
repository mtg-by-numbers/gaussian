//! `gx-front::lower::lanes::permit_moved`: a play permission over the card an
//! earlier instruction just milled (CR 305.1, 601.3, 611.2a, 701.17a).
//!
//! "Mill a card. You may play that card this turn." is two instructions of the
//! release: a `Mill` of the controller (result `r`), then a
//! `CreateContinuousEffect` over the controller whose one change is a
//! `PlayPermission` for `One(Result { index 0, After, r })`, `filter` `Any`,
//! `duration` `EndOfTurn`. The card lies in a graveyard, or in exile when it was put there
//! instead (CR 614.1a), and may be played from either: the origins are both zones. It lowers to [`Effect::MayPlayThisTurn`] over
//! `ObjSet::Moved(i)`, `i` the mill's effect index: the mill is the body's first
//! instruction, so no earlier instruction shifts the index. `Either` lets the
//! card be cast or played as a land; `CastSpell` only cast.
//!
//! "Look at the top three cards of your library. Put one of them into your hand, put one of them on
//! the bottom of your library, and exile one of them. You may play the exiled card this turn" is the
//! same permission after a look ([`exiled_by_look`]) whose chain is the body's first instructions, out
//! of exile alone; the look is one effect, and its moved set is the cards it exiled.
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
    if let Some((at, r)) = exiled_by_look(ins)
        && let Some((cards, cast_only)) = ins.get(at).and_then(|p| permission(p, &["Exile"]))
        && of_result(cards, r)
    {
        let effect = i64::try_from(lead).map_err(|_| shape("permission over a milled card"))?;
        let mut out = ins.to_vec();
        out[at] = over(effect, cast_only);
        return Ok(Some(out));
    }
    let [mill, perm, ..] = ins else {
        return Ok(None);
    };
    let Some(r) = result_of_mill(mill) else {
        return Ok(None);
    };
    let Some((_, cast_only)) = permission(perm, &["Exile", "Graveyard"]).filter(|(cards, _)| of_result(cards, r)) else {
        return Ok(None);
    };
    let Ok(effect) = i64::try_from(lead) else {
        return Err(shape("permission over a milled card"));
    };
    let mut out = ins.to_vec();
    out[1] = over(effect, cast_only);
    Ok(Some(out))
}

/// The rewritten permission over the cards effect `effect` moved.
fn over(effect: i64, cast_only: bool) -> Value {
    let obj = |m: Vec<(&str, Value)>| Value::Obj(m.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    obj(vec![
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
    ])
}

/// The instructions of a look that starts the body and exiles the last of its cards, and the result
/// of that exile (`library::look_read::BOTTOM_THEN_EXILE`).
fn exiled_by_look(ins: &[Value]) -> Option<(usize, i64)> {
    use crate::lower::library::look_read::{BOTTOM_THEN_EXILE, read};
    let (used, parts) = read(ins, 0)?;
    let exiles = |(k, v): &(&str, Value)| *k == "rest" && v.str() == Some(BOTTOM_THEN_EXILE);
    let r = args(ins.get(used.checked_sub(1)?)?).get("result")?.int()?;
    parts.ok()?.iter().any(exiles).then_some((used, r))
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

/// The cards the controller may play this turn by `inst`, out of the zones `from`, and whether it is cast only
/// (CR 601.3, 305.1).
fn permission<'a>(inst: &'a Value, from: &[&str]) -> Option<(&'a Value, bool)> {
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
        || !p.get("origins")?.arr()?.iter().map(Value::str).eq(from.iter().copied().map(Some))
    {
        return None;
    }
    let cards = p.get("cards")?;
    match p.get("action").and_then(Value::str)? {
        "Either" => Some((cards, false)),
        "CastSpell" => Some((cards, true)),
        _ => None,
    }
}

/// Whether `cards` is the one card of result `r`.
fn of_result(cards: &Value, r: i64) -> bool {
    let res = args(args(cards));
    kind(cards) == Some("One")
        && kind(args(cards)) == Some("Result")
        && res.get("phase").and_then(Value::str) == Some("After")
        && res.get("index").and_then(Value::int) == Some(0)
        && res.get("result").and_then(Value::int) == Some(r)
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
