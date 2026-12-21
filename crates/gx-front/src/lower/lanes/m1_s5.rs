//! `gx-front::lower::lanes::m1_s5`: the M1S-5 lane's lowering. A trigger on
//! one or more counters being put on an object (CR 603.2, 122.1a), the
//! release's subject batch around that event (CR 603.2c), and a
//! once-each-turn limit (CR 603.2h). A trigger on counters being removed
//! (CR 603.2, 122.6), by a player when it names one: alone, each counter is an
//! occurrence (CR 603.2c); in the subject batch, one removal is. The lane
//! keeps its lowering in this one file (SEAM-M1); every other shape falls
//! through to the shared lowering.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;
use crate::lower::filter::{filter, player_set};
use crate::lower::{Refusal, null};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Counter;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "EventSpec::Counters",
    "BatchPer::Subject",
    "CounterChange::Put",
    "CounterChange::Removed",
    "CounterKind::PowerToughness",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    triggered: Some(triggered),
    trigger_event: Some(event),
    ..Hooks::NONE
};

fn null_v() -> &'static Value {
    &Value::Null
}

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(null_v())
}

/// A counter kind: +1/+1 and -1/-1 (CR 122.1a); a named counter is M1L-9b's.
fn counter(k: &Value) -> Result<Counter, Refusal> {
    match k.get("PowerToughness").and_then(Value::arr) {
        Some([p, t]) if p.int() == Some(1) && t.int() == Some(1) => Ok(Counter::PlusOne),
        Some([p, t]) if p.int() == Some(-1) && t.int() == Some(-1) => Ok(Counter::MinusOne),
        _ => Err("CounterKind::Named".into()),
    }
}

/// `{"Counters":{"change":...,"kind":...,"objects":...,"by":...}}` as one
/// [`TriggerEvent::CountersPut`], or for `Removed` one
/// [`TriggerEvent::CountersRemoved`] of any object counter kind (none: any
/// kind), each counter an occurrence when `each` (CR 603.2c, 122.6).
fn counters_event(a: &Value, each: bool) -> Result<TriggerEvent, Refusal> {
    let by = if null(a.get("by")) {
        None
    } else {
        Some(player_set(field(a, "by"))?)
    };
    let objects = filter(field(a, "objects"))?;
    match field(a, "change").str() {
        Some("Put") => Ok(TriggerEvent::CountersPut {
            objects,
            counter: counter(field(a, "kind"))?,
            by,
        }),
        Some("Removed") => Ok(TriggerEvent::CountersRemoved {
            objects,
            counter: match a.get("kind") {
                Some(k) if !k.is_null() => Some(crate::lower::counter::object_kind(k)?),
                _ => None,
            },
            by,
            each,
        }),
        other => Err(format!("CounterChange::{}", other.unwrap_or("?"))),
    }
}

/// The inner event of the release's `{"Batch":{"per":"Subject",...}}` when it
/// wraps a counters-put event this lane lowers: the engine emits one
/// `AddCounters` event per receiving permanent (CR 603.2c, 122.1a), so the
/// subject batch is that event. Any other subject batch keeps the shared
/// `BatchPer::Subject` refusal.
fn subject_batch_inner(ev: &Value) -> Option<Value> {
    let Some([(k, a)]) = ev.obj() else {
        return None;
    };
    if k != "Batch" || field(a, "per").str() != Some("Subject") {
        return None;
    }
    if !null(a.get("count")) || !null(a.get("including")) {
        return None;
    }
    let inner = field(a, "event");
    let Some([(ik, ia)]) = inner.obj() else {
        return None;
    };
    if ik != "Counters" {
        return None;
    }
    counters_event(ia, false).ok().map(|_| inner.clone())
}

/// The counters event of the release's subject batch, already lowered.
fn subject_batch_event(ev: &Value) -> Option<TriggerEvent> {
    let inner = subject_batch_inner(ev)?;
    let Some([(k, a)]) = inner.obj() else {
        return None;
    };
    if k != "Counters" {
        return None;
    }
    counters_event(a, false).ok()
}

/// One `EventSpec`: this lane's counters event, its release's subject batch,
/// else the shared arms.
fn event(v: &Value) -> Answer<TriggerEvent> {
    if let Some([(k, a)]) = v.obj() {
        if k == "Counters" {
            return Some(counters_event(a, true));
        }
        if k == "Batch" && field(a, "per").str() == Some("Subject") {
            // Only the counters event on the source; every other subject batch
            // keeps today's refusal, never lowers as the wrong grouping.
            return subject_batch_event(v).map(Ok);
        }
    }
    None
}

/// The same value with `per_turn` cleared, so the shared `triggered` lowers
/// the rest of the ability and does not refuse the limit this lane owns.
fn without_per_turn(x: &Value) -> Value {
    let members = x
        .obj()
        .unwrap_or(&[])
        .iter()
        .map(|(k, v)| {
            if k != "limits" {
                return (k.clone(), v.clone());
            }
            let limits = v
                .obj()
                .unwrap_or(&[])
                .iter()
                .map(|(n, x)| {
                    if n == "per_turn" {
                        (n.clone(), Value::Null)
                    } else {
                        (n.clone(), x.clone())
                    }
                })
                .collect();
            (k.clone(), Value::Obj(limits))
        })
        .collect();
    Value::Obj(members)
}

/// A triggered ability's `per_turn: 1` (CR 603.2h) as the
/// [`TriggerEvent::OnceEachTurn`] wrapper around its event, after the shared
/// lowering has lowered the rest: its own limit, never "the first time each
/// turn" ([`TriggerEvent::NthEachTurn`] with one).
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    let l = field(x, "limits");
    if l.get("per_turn").and_then(Value::int) != Some(1) || !null(l.get("total")) {
        return None;
    }
    let x2 = without_per_turn(x);
    let ev2 = subject_batch_inner(ev).unwrap_or_else(|| ev.clone());
    Some(shared_triggered(&x2, &ev2).map(|a| match a {
        Ability::Triggered { event, body } => Ability::Triggered {
            event: TriggerEvent::OnceEachTurn(Box::new(event)),
            body,
        },
        other => other,
    }))
}
