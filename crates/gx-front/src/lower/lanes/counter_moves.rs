//! `gx-front::lower::lanes::counter_moves`: counters of one kind moved from one
//! object onto another, and the counters of one kind an object has put on another.
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `MoveCounters { actor: you, amount, from: One(a), kind, to: One(b) }` | `Effect::MoveCounters { from: a, to: b, counter, count }`; `amount` `One` is 1, `All` is every one of the kind, `Exactly(n)` is `n` | 122.5 |
//! | `DuplicateCounters { copies: All, from: On(One(a)), kind, to }` | `Effect::AddCounters { on: to, counter, count: CountersOn(Some(kind), a) }` | 122.8, 608.2h |
//!
//! A move is one removal and one placement, and neither happens when one cannot
//! (CR 122.5); a placement of the counters an object has or had moves nothing
//! (CR 122.8). What stays refused, by name: no kind ("a counter", "its
//! counters": `shape:moved counter kind`), a number the player picks
//! (`shape:moved counter amount`), a mover other than the ability's controller
//! (`shape:counter mover`), and counters from or onto several objects
//! (`shape:moved counters' object`).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, counter, filter, kind, shape};
use crate::toggle;
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::MoveCounters",
    "MovedCounters::One",
    "MovedCounters::All",
    "MovedCounters::Exactly",
    "Operation::DuplicateCounters",
    "CounterCopies::All",
    "CounterSource::On",
];

/// This lane's hooks: the two effects.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

fn effect(op: &str, a: &Value) -> Answer<Effect> {
    match op {
        "MoveCounters" => Some(moved(a)),
        "DuplicateCounters" => Some(copied(a)),
        _ => None,
    }
}

/// The one kind named (CR 122.1); "a counter" and "its counters" name none.
fn one_kind(a: &Value) -> Result<Counter, Refusal> {
    match a.get("kind").unwrap_or(&Value::Null) {
        Value::Null => Err(shape("moved counter kind")),
        k => counter::object_kind(k),
    }
}

/// The one object of a set: a reference, or the object the trigger fired for.
fn one_object(v: Option<&Value>) -> Result<ObjRef, Refusal> {
    match filter::set(v.unwrap_or(&Value::Null))? {
        ObjSet::One(o) => Ok(o),
        ObjSet::EventGroup => Ok(ObjRef::EventSubject),
        _ => Err(shape("moved counters' object")),
    }
}

/// The object set of a recipient, `None` for players (CR 122.1f).
fn objects(v: Option<&Value>) -> Option<&Value> {
    v.filter(|v| kind(v) == Some("Objects")).map(args)
}

/// `MoveCounters` (CR 122.5).
fn moved(a: &Value) -> Result<Effect, Refusal> {
    let actor = filter::player_set(a.get("actor").unwrap_or(&Value::Null))?;
    if actor != PlayerSet::One(PlayerRef::You) {
        return Err(shape("counter mover"));
    }
    let amount = a.get("amount").unwrap_or(&Value::Null);
    let count = match (amount.str(), amount.get("Exactly")) {
        // Wrong lowering (CR 122.5): every counter of the kind moves, not one.
        (Some("One"), _) if toggle::on("one-moved-counter-is-all") => None,
        (Some("One"), _) => Some(Num::Fixed(1)),
        (Some("All"), _) => None,
        (_, Some(n)) => Some(filter::number(n)?),
        _ => return Err(shape("moved counter amount")),
    };
    Ok(Effect::MoveCounters {
        from: one_object(a.get("from"))?,
        to: one_object(a.get("to"))?,
        counter: one_kind(a)?,
        count,
    })
}

/// `DuplicateCounters` of one kind: as many as `from` has, or had as it left (CR 122.8).
fn copied(a: &Value) -> Result<Effect, Refusal> {
    if a.get("copies").and_then(Value::str) != Some("All") {
        return Err(shape("counter copies"));
    }
    let k = one_kind(a)?;
    let from = one_object(objects(a.get("from").and_then(|f| f.get("On"))))?;
    let on = filter::set(objects(a.get("to")).unwrap_or(&Value::Null))?;
    let count = if toggle::on("copied-counters-are-one") {
        // Wrong lowering (CR 122.8): one counter, not as many as the object had.
        Num::Fixed(1)
    } else {
        Num::Expr(Box::new(Expr::CountersOn(Some(k), from)))
    };
    Ok(Effect::AddCounters {
        on,
        counter: k,
        count,
    })
}
