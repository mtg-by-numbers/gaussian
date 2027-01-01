//! `gx-front::lower::lanes::each_pick`: a loop over players whose body is one pick
//! of a card, with the move of the picked cards after the loop (CR 608.2c, 608.2d, 101.4).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `ForEachPlayer { body: [ChooseObjects { result: r }] }`, then `Move { Selected(r) }`, a pick of the player's own cards, nothing later reading `Selected(r)` | the loop with the move as the body's second instruction: `ForEachPlayer { body: [ChooseCards { to }] }` |
//!
//! The move outside the loop moves every seat's pick, and the compiler gathers
//! every seat's pick before the cards move (`gx-compile` `players::chosen`), so
//! the one pick list of each seat is the loop body and the move is its
//! destination. Any other loop keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1_t15::effect_op;
use crate::lower::picks::reads;
use crate::json::Value;
use crate::lower::{Refusal, args, kind};
use gx_ir::effect::Effect;

/// This lane's hooks: none; [`pair`] is asked from `lower::ability::lane_pair`.
pub const HOOKS: Hooks = Hooks::NONE;

/// Whether `objects` is a `Zone` set over some players' graveyard.
pub(super) fn graveyards(objects: &Value) -> bool {
    kind(objects) == Some("Zone")
        && args(objects)
            .get("scope")
            .and_then(|s| s.get("Players"))
            .and_then(|p| p.get("zone"))
            .and_then(Value::str)
            == Some("Graveyard")
}

/// The loop at `ins[at]` and the move after it, lowered as one loop whose body
/// picks and moves (CR 608.2c, 608.2d).
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let each = ins.get(at)?;
    if kind(each) != Some("ForEachPlayer") {
        return None;
    }
    let body = args(each).get("body")?;
    let [pick] = body.get("instructions")?.arr()? else {
        return None;
    };
    let (Some(r), "ChooseObjects", choice) = effect_op(pick)? else {
        return None;
    };
    // One of each kind is several picks kept as one set, which the loop makes: `pick_set` reads it.
    let kinds = |c: &Value| c.get("OneForEach").is_some();
    if choice.get("constraints").and_then(Value::arr).is_some_and(|c| c.iter().any(kinds)) {
        return None;
    }
    let mv = ins.get(at + 1)?;
    let (_, "Move", ma) = effect_op(mv)? else {
        return None;
    };
    let sel = ma.get("objects")?;
    if kind(sel) != Some("Selected") || args(sel).int() != Some(r) {
        return None;
    }
    if ins[at + 2..].iter().any(|i| reads(i, r, "Selected")) {
        return None;
    }
    // A pick from one kept set with each its chooser is one pick list over all the picks
    // (`pick_set`); only a pick and move of the player's own cards is a loop of its own.
    super::m1_t15::matched(&[pick.clone(), mv.clone()], 0)?;
    let grown = |v: &Value| match v {
        Value::Obj(kv) => Value::Obj(
            kv.iter()
                .map(|(k, x)| match (k.as_str(), x) {
                    ("instructions", _) => (k.clone(), Value::Arr(vec![pick.clone(), mv.clone()])),
                    _ => (k.clone(), x.clone()),
                })
                .collect(),
        ),
        other => other.clone(),
    };
    let one = |k: &str, x: &Value| {
        let x = if k == "body" { grown(x) } else { x.clone() };
        (k.to_owned(), x)
    };
    let Value::Obj(kv) = args(each) else {
        return None;
    };
    let rebuilt = Value::Obj(vec![
        ("kind".to_owned(), Value::Str("ForEachPlayer".to_owned())),
        ("args".to_owned(), Value::Obj(kv.iter().map(|(k, x)| one(k, x)).collect())),
    ]);
    crate::lower::players::instruction(&rebuilt).map(|e| (2, e))
}
