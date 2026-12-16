//! "Creatures dealt damage this way" in a spell (CR 120.1, 120.3, 608.2c).
//!
//! The release writes the read as `DamagedBy(r)`, `r` the `result` id of an earlier
//! `DealDamage` of the same body. A spell is one object for the whole of its
//! resolution (CR 400.7), so the objects its own `DealDamage` hurt are exactly the
//! objects it dealt damage to this turn: `Filter::WasDealtDamageBy(Source)`. That
//! holds only when the spell has one damage instruction, from itself, and no delayed trigger; any other
//! source, a second damage kind or a delayed trigger refuses `shape:damaged this way`.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{Refusal, kind, shape};
use crate::json::Value;
use gx_ir::filter::{Filter, ObjRef};
use std::cell::Cell;

std::thread_local! {
    /// The result id of the one damage instruction the spell being lowered has.
    static RESULT: Cell<Option<i64>> = const { Cell::new(None) };
}

struct Restore(Option<i64>);
impl Drop for Restore {
    fn drop(&mut self) {
        RESULT.set(self.0);
    }
}

/// The operation of an `Effect` instruction.
fn operation(ins: &Value) -> &Value {
    ins.get("args")
        .and_then(|a| a.get("operation"))
        .unwrap_or(&Value::Null)
}

/// Whether `op` is a damage kind (a deal, a fight, a divided deal and so on).
fn damaging(op: &Value) -> bool {
    kind(op).is_some_and(|k| k.contains("Damage") || k.contains("Fight"))
}

/// Whether `v` holds a delayed trigger anywhere: its source is the spell's card
/// after it left the stack, a new object (CR 400.7), so the spell's damage pair
/// names no one for it.
fn delays(v: &Value) -> bool {
    kind(v) == Some("CreateTrigger")
        || v.arr().is_some_and(|a| a.iter().any(delays))
        || v.obj().is_some_and(|o| o.iter().any(|(_, x)| delays(x)))
}

/// The result id of the only damage instruction of the spell body `x`, when it is
/// a `DealDamage` from the spell itself.
fn only_damage(x: &Value) -> Option<i64> {
    let ins = x.get("body")?.get("instructions")?.arr()?;
    if ins.iter().any(delays) {
        return None;
    }
    let mut hits = ins.iter().filter(|i| damaging(operation(i)));
    let one = hits.next()?;
    if hits.next().is_some() {
        return None;
    }
    let op = operation(one);
    let from_spell = kind(op) == Some("DealDamage")
        && op
            .get("args")
            .and_then(|a| a.get("source"))
            .is_some_and(|s| kind(s) == Some("Source"));
    let id = one.get("args")?.get("result")?.int()?;
    (from_spell && id != i64::from(u32::MAX)).then_some(id)
}

/// Runs `f` with the spell `x`'s damage instruction known to `DamagedBy`.
pub(crate) fn with_spell<T>(x: &Value, f: impl FnOnce() -> T) -> T {
    let _g = Restore(RESULT.replace(only_damage(x)));
    f()
}

/// `DamagedBy(r)`: the object was dealt damage by the spell's own instruction.
pub(crate) fn filter(a: &Value) -> Result<Filter, Refusal> {
    if a.int().is_none() || RESULT.get() != a.int() {
        return Err(shape("damaged this way"));
    }
    if crate::toggle::on("damaged-by-every-object") {
        return Ok(Filter::Any);
    }
    Ok(Filter::WasDealtDamageBy(ObjRef::Source))
}
