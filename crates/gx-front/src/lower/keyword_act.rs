//! `gx-front::lower::keyword_act`: `KeywordAction`s that lower to
//! [`Effect::KeywordAct`] (CR 701). Design: `docs/hld/02-ir-program-filters.md`.

use super::filter::{number, obj_ref, player_set, set, set_list};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::effect::{Effect, KeywordAct};
use gx_ir::filter::PlayerSet;

/// The member `k` of an object, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Lowers `KeywordAction::Connive` (CR 701.50a): the one permanent named
/// connives, and the actor is that object's controller. A count is a number
/// ("connives 2", CR 701.50e); an actor other than the object's controller
/// refuses by its shape.
pub(super) fn connive(a: &Value, x: &Value) -> Result<Effect, Refusal> {
    if super::statics::check_keys(x, &["amount", "object"]).is_err() {
        return Err(shape("connive"));
    }
    let actor = field(a, "actor");
    let by_controller = kind(actor) == Some("One")
        && kind(args(actor)) == Some("ControllerOf")
        && args(args(actor)) == field(x, "object");
    if !by_controller {
        return Err(shape("connive actor"));
    }
    let n = match x.get("amount") {
        None | Some(Value::Null) => gx_ir::value::Value::Fixed(1),
        Some(v) => number(v)?,
    };
    Ok(Effect::KeywordAct(Box::new(KeywordAct::Connive(
        obj_ref(field(x, "object"))?,
        n,
    ))))
}

/// The most extra turns one instruction unrolls ("two extra turns", CR 500.7).
const MAX_EXTRA_TURNS: i64 = 4;

/// Whether `actor` is "you", the controller of the ability.
fn is_you(actor: &Value) -> bool {
    kind(actor) == Some("One") && kind(args(actor)) == Some("AbilityController")
}

/// `KeywordAction::TakeExtraTurn`, `Monstrosity` and a single object's
/// `PhaseOut` (CR 500.7, 701.37a, 702.26a): `None` for any other action.
pub(super) fn turn_phase(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let actor = field(a, "actor");
    if let Some(x) = act.get("TakeExtraTurn") {
        return Some(extra_turn(actor, x));
    }
    if let Some(x) = act.get("Monstrosity") {
        return Some(monstrosity(actor, x));
    }
    let x = act.get("PhaseOut").filter(|x| x.get("object").is_some())?;
    Some(phase_out(actor, x))
}

/// "Take an extra turn": the actor is one player ("you" or a target); a count
/// is a constant of 1 to 4, unrolled into one turn each (CR 500.7).
fn extra_turn(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["times"]).map_err(|_| shape("extra turn"))?;
    let n = match x.get("times") {
        None | Some(Value::Null) => 1,
        Some(t) if kind(t) == Some("Constant") => match args(t).int() {
            Some(n) if (1..=MAX_EXTRA_TURNS).contains(&n) => n as usize,
            _ => return Err(shape("extra turn times")),
        },
        Some(_) => return Err(shape("extra turn times")),
    };
    let PlayerSet::One(p) = player_set(actor)? else {
        return Err(shape("extra turn actor"));
    };
    let turn = Effect::KeywordAct(Box::new(KeywordAct::ExtraTurn(p)));
    Ok(vec![turn; n])
}

/// "Monstrosity N": the source permanent's controller is the actor and the
/// subject is the source (CR 701.37a).
fn monstrosity(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["amount", "subject"]).map_err(|_| shape("monstrosity"))?;
    if !is_you(actor) || !matches!(x.get("subject"), None | Some(Value::Null)) {
        return Err(shape("monstrosity actor"));
    }
    let n = number(field(x, "amount"))?;
    Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::Monstrosity(
        n,
    )))])
}

/// "Become the monarch" (CR 726.2) and "venture into the dungeon" (CR 701.49a; naming a
/// dungeon, CR 701.49d, is not in the data): one effect of the actor; `None` for any other action.
pub(super) fn player_action(a: &Value, act: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let k @ ("BecomeMonarch" | "Venture") = act.str()? else {
        return None;
    };
    Some(match (player_set(field(a, "actor")), k) {
        (Err(e), _) => Err(e),
        (Ok(PlayerSet::One(p)), "Venture") => Ok(vec![Effect::Venture(p)]),
        (Ok(PlayerSet::One(p)), _) => Ok(vec![Effect::BecomeMonarch(p)]),
        (Ok(_), "Venture") => Err(super::shape("venture actor")),
        (Ok(_), _) => Err(super::shape("monarch actor")),
    })
}

/// "[Object] phases out": one object by reference, for its controller.
fn phase_out(actor: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    super::statics::check_keys(x, &["object"]).map_err(|_| shape("phase out"))?;
    if !is_you(actor) {
        return Err(shape("phase out actor"));
    }
    let o = obj_ref(field(x, "object"))?;
    let s = gx_ir::filter::ObjSet::One(o);
    Ok(vec![Effect::KeywordAct(Box::new(KeywordAct::PhaseOut(s)))])
}

/// `Operation::KeywordEach` of `PhaseOut` (CR 702.26a): one `PhaseOut` per set
/// of the objects (a union of targets is several sets), for the caller to
/// join in one batch (CR 608.2f). A phase-out "until" an event refuses by its
/// shape.
pub(super) fn keyword_each(a: &Value) -> Result<Vec<Effect>, Refusal> {
    let phase = field(field(a, "action"), "PhaseOut");
    if !matches!(phase.get("until"), None | Some(Value::Null)) || !is_you(field(a, "actor")) {
        return Err(shape("phase out each"));
    }
    if super::statics::check_keys(a, &["action", "actor", "objects"]).is_err() {
        return Err(shape("keyword each"));
    }
    // A word of five or more targets stays one set (`lanes::m1_t4::big_word`).
    let objects = field(a, "objects");
    let mut sets = Vec::new();
    if super::lanes::m1_t4::big_word(objects) {
        sets.push(set(objects)?);
    } else {
        set_list(objects, &mut sets)?;
    }
    let phase = |s| Effect::KeywordAct(Box::new(KeywordAct::PhaseOut(s)));
    Ok(sets.into_iter().map(phase).collect())
}
