//! `gx-front::lower::anyof`: the anyof lowering family: a triggered ability whose event is any of several, one ability per event (CR 603.2, 603.2c).
//!
//! "Whenever A or B" is several triggered abilities with one body, one
//! per alternative. One occurrence triggers an ability once (CR 603.2c), so
//! the split is sound only when no occurrence matches two alternatives:
//! [`overlap`] decides that, and a pair it cannot prove disjoint refuses
//! `shape:any of overlap`.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::filter::{Filter, ObjRef, Zone};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &["EventSpec::AnyOf"];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "anyof/1";

/// The abilities one printed ability `a` lowers to (a trigger on any of
/// several events, CR 603.2; `super::ability::triggered` lowers the
/// ability for one event), or `None` for today's path (`super::lower`,
/// before `mech::ability`).
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("Triggered") {
        return None;
    }
    let x = args(a);
    let [(k, alts)] = x.get("event")?.obj()? else {
        return None;
    };
    let alts = alts.arr().filter(|v| k == "AnyOf" && !v.is_empty())?;
    Some(split(x, alts))
}

/// One ability per alternative of `alts`, each lowered with the printed
/// ability's own body, after the overlap check.
fn split(x: &Value, alts: &[Value]) -> Result<Vec<Ability>, Refusal> {
    let mut out = Vec::with_capacity(alts.len());
    for ev in alts {
        out.push(super::ability::triggered(x, ev)?);
    }
    let events: Vec<&TriggerEvent> = out
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered { event, .. } => Some(event),
            _ => None,
        })
        .collect();
    for (i, a) in events.iter().enumerate() {
        if events.iter().skip(i + 1).any(|b| overlap(a, b)) {
            return Err(shape("any of overlap"));
        }
    }
    Ok(out)
}

/// The engine event an alternative hears: two alternatives of different
/// classes never match one occurrence. Every move away from the
/// battlefield or into a graveyard is one class: the engine's rows for them
/// (die, leave, leave to exile, to graveyard) overlap.
#[derive(PartialEq, Eq)]
enum Class {
    Enter,
    Moves,
    Step(u8),
    Other(u8),
}

fn class(e: &TriggerEvent) -> Class {
    use TriggerEvent as T;
    match e {
        T::ZoneChange {
            to: Zone::Battlefield,
            ..
        } => Class::Enter,
        T::ZoneChange { .. } | T::Leaves(_) => Class::Moves,
        T::Step { step, .. } => Class::Step(*step as u8),
        T::Attacks(_) => Class::Other(0),
        T::Blocks(_) => Class::Other(1),
        T::BecomesTapped(_) => Class::Other(2),
        T::Cast { .. } => Class::Other(3),
        T::Draws(_) => Class::Other(4),
        T::GainsLife(_) => Class::Other(5),
        T::LosesLife(_) => Class::Other(6),
        T::Damage(_) => Class::Other(7),
        T::Discards(_) => Class::Other(8),
        T::Batch(inner) => class(inner),
    }
}

fn objects(e: &TriggerEvent) -> Option<&Filter> {
    use TriggerEvent as T;
    match e {
        T::ZoneChange { objects, .. } => Some(objects),
        T::Leaves(f) | T::Attacks(f) | T::Blocks(f) | T::BecomesTapped(f) => Some(f),
        T::Batch(inner) => objects(inner),
        _ => None,
    }
}

fn is_source(f: &Filter) -> bool {
    match f {
        Filter::SameObject(ObjRef::Source) => true,
        Filter::AllOf(v) => v.iter().any(is_source),
        _ => false,
    }
}

fn not_source(f: &Filter) -> bool {
    match f {
        Filter::Not(b) => matches!(**b, Filter::SameObject(ObjRef::Source)),
        Filter::AllOf(v) => v.iter().any(not_source),
        _ => false,
    }
}

/// Whether one occurrence can match both `a` and `b` (CR 603.2c): they hear
/// the same class of engine event and are not provably disjoint, by
/// destination zone or by "this" against "another".
pub fn overlap(a: &TriggerEvent, b: &TriggerEvent) -> bool {
    let a = match a {
        TriggerEvent::Batch(inner) => inner.as_ref(),
        other => other,
    };
    let b = match b {
        TriggerEvent::Batch(inner) => inner.as_ref(),
        other => other,
    };
    if class(a) != class(b) {
        return false;
    }
    if let (TriggerEvent::ZoneChange { to: x, .. }, TriggerEvent::ZoneChange { to: y, .. }) = (a, b)
        && x != y
    {
        return false;
    }
    match (objects(a), objects(b)) {
        (Some(f), Some(g)) => !((is_source(f) && not_source(g)) || (is_source(g) && not_source(f))),
        _ => true,
    }
}
