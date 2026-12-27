//! `gx-front::lower::lanes::m1_s1`: the M1S-1 lane's lowering, the cost part
//! that moves objects (CR 118.3, 602.2b). `Move` as a cost part is a move of
//! the objects of one set to their owners' hands (CR 400.3) or to exile
//! (CR 406.2), the activator choosing which; it lowers to
//! [`CostPart::Move`]. Any other destination, a visibility other than face
//! up, an arrival that carries counters or states, a count that is not a
//! constant, and a second selection keep their shared refusals.

use super::Hooks;
use crate::json::Value;
use crate::lower::{Refusal, args, empty, filter, kind, shape};
use gx_ir::cost::CostPart;
use gx_ir::effect::Destination;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["CostPart::Move"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    cost_part: Some(cost_part),
    ..Hooks::NONE
};

/// The field `k` of `v`, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// A `Move` cost part (CR 118.3); `None` keeps today's refusal for every
/// other cost part.
fn cost_part(op: &str, a: &Value) -> Option<Result<CostPart, Refusal>> {
    (op == "Move").then(|| mv(a))
}

fn mv(a: &Value) -> Result<CostPart, Refusal> {
    let [sel] = field(a, "selections").arr().unwrap_or(&[]) else {
        return Err(shape("cost move selections"));
    };
    let (objects, choose) = (field(sel, "objects"), field(sel, "choose"));
    // CR 118.3: with no number chosen the cost moves every object of the set. A cost part
    // holds one number, so only a set that is one object is read.
    if choose.is_null() && !one_object(objects) {
        return Err(shape("cost move all"));
    }
    Ok(CostPart::Move {
        set: filter::set(objects)?,
        count: count(choose)?,
        to: destination(field(a, "destination"))?,
    })
}

/// Whether `set` is one object by its form: a reference to one, or one card taken off a
/// zone's top.
fn one_object(set: &Value) -> bool {
    match kind(set) {
        Some("One") => true,
        Some("Take") => {
            let n = field(args(set), "count");
            kind(n) == Some("Constant") && args(n).int() == Some(1)
        }
        _ => false,
    }
}

/// The number of objects: one when nothing is chosen, else an exact constant
/// of 1 to 255.
fn count(c: &Value) -> Result<u8, Refusal> {
    if c.is_null() {
        return Ok(1);
    }
    let n = c.get("Exactly").and_then(|e| {
        (kind(e) == Some("Constant"))
            .then(|| args(e).int())
            .flatten()
    });
    n.and_then(|n| u8::try_from(n).ok())
        .filter(|&n| n >= 1)
        .ok_or_else(|| shape("cost move count"))
}

/// An owner's hand or face-up exile, arriving plain.
fn destination(d: &Value) -> Result<Destination, Refusal> {
    let Some([(k, a)]) = d.obj() else {
        return Err(format!("MovementDestination::{}", d.str().unwrap_or("?")));
    };
    crate::fields::read(a);
    let arrival = a.get("arrival").unwrap_or(a);
    if !(empty(arrival.get("counters")) && empty(arrival.get("states"))) {
        return Err(shape("cost move arrival"));
    }
    match k.as_str() {
        "OwnersHand" => Ok(Destination::Hand),
        "Exile" if field(a, "visibility").str() == Some("FaceUp") => Ok(Destination::Exile),
        other => Err(format!("MovementDestination::{other}")),
    }
}
