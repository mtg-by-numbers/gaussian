//! `gx-front::lower::lanes::while_source`: a continuous effect for as long as
//! its source stays on the battlefield (CR 611.2b, 400.7).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `CreateContinuousEffect { duration: WhileOnBattlefield(Source), .. }` | `Continuous { duration: WhileSourcePhasedIn, .. }` | 611.2b, 702.26f |
//! | `CreateContinuousEffect { duration: UntilEvent(Object { LeavesBattlefield, SameObject(Source) }), .. }` | `Continuous { duration: WhileSourceOnBattlefield, .. }` | 611.2a, 702.26d |
//! | `CreateContinuousEffect { duration: WhileControlled(Source, AbilityController), .. }` | `Continuous { duration: WhileYouControlSource, .. }` | 611.2b, 800.4a |
//! | `CreateContinuousEffect { duration: WhileMatches { Source, Tapped }, .. }` | `Continuous { duration: WhileSourceTapped, .. }` | 611.2b |
//! | `CreateContinuousEffect { duration: WhileMatches { Affected, Counters > 0 }, .. }` on one object | `Continuous { duration: WhileAffectedHasCounter(k), .. }` | 611.2b, 122.1 |
//! | `SetTapped(Zone)` then `CreateContinuousEffect` on `Transition { Before, r }` | `ObjSet::Moved(i)` of the tapped zone set | 608.2c, 611.2c |
//! | `SetTapped(Zone)` of untapped permanents only ("tap all untapped Islands") then any read of `Transition { Before, r }` ("damage equal to the number of Islands tapped this way") | `ObjSet::Moved(i)` | 608.2c, 701.26a |
//!
//! The shared `check_effect` reads the duration. The census names it by kind,
//! `Duration::WhileOnBattlefield`, which also stands for other containers
//! (a replacement, a phase-out, an exile until a target leaves) that are not
//! lowered; [`exempt`] spares the kind only inside an ability whose every
//! `WhileOnBattlefield` is the duration of a `CreateContinuousEffect` of the
//! source, so the other containers keep their refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::Hooks;
use super::m1_thisway::{EFFECT, Swap, with};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::effects::{
    until_source_leaves, while_counter, while_source, while_source_tapped,
    while_you_control_source,
};
use crate::lower::{args, kind, shape};

/// The parser kinds this lane lowers: none of its own (the kind is shared).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: it only spares a refusal; the lowering is shared.
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// `Duration::WhileOnBattlefield`, `Duration::WhileControlled` or
/// `Duration::WhileMatches` inside an ability whose every such duration
/// belongs to a `CreateContinuousEffect` of the source (CR 611.2b).
fn exempt(a: &Value, k: &str) -> bool {
    let (key, ours): (&str, fn(&Value) -> bool) = match k {
        "Duration::WhileOnBattlefield" => ("WhileOnBattlefield", |a| dur(a, while_source)),
        // "Until this leaves the battlefield" (CR 611.2a, 702.26d).
        "Duration::UntilEvent" => ("UntilEvent", |a| dur(a, until_source_leaves)),
        "Duration::WhileControlled" => ("WhileControlled", |a| dur(a, while_you_control_source)),
        "Duration::WhileMatches" => ("WhileMatches", |a| {
            dur(a, while_source_tapped) || while_counter(a).is_some()
        }),
        _ => return false,
    };
    let (all, own) = count(a, key, ours);
    own > 0 && all == own
}

/// Whether the `duration` of the effect `a` is one `ours` accepts.
fn dur(a: &Value, ours: fn(&Value) -> bool) -> bool {
    a.get("duration").is_some_and(ours)
}

/// `n` when it is `Transition { phase: Before, result: r }` read by a
/// `CreateContinuousEffect` (not a next-untap-step effect) and `r` names an
/// earlier `SetTapped` of a battlefield zone set that lowers to one effect:
/// the node marked with that effect's index (CR 608.2c, 611.2c).
pub(super) fn tapped_ref(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let op_j = args(&ins[j]).get("operation").unwrap_or(&Value::Null);
    let effect = kind(op_j) == Some("CreateContinuousEffect")
        && !crate::lower::untap_next::lasts_to_next_untap(args(op_j));
    if kind(n) != Some("Transition")
        || n.get(EFFECT).is_some()
        || args(n).get("phase").and_then(Value::str) != Some("Before")
    {
        return Ok(None);
    }
    let Some(r) = args(n).get("result").and_then(Value::int) else {
        return Ok(None);
    };
    let Some(i) = ins[..j].iter().position(|x| {
        kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r)
    }) else {
        return Ok(None);
    };
    let op = args(&ins[i]).get("operation").unwrap_or(&Value::Null);
    let o = args(op);
    if kind(op) != Some("SetTapped")
        || o.get("tapped") != Some(&Value::Bool(true))
        || kind(o.get("objects").unwrap_or(&Value::Null)) != Some("Zone")
    {
        return Ok(None);
    }
    // CR 701.26a: a permanent that is already tapped is not tapped by the
    // effect, so any read of "tapped this way" needs a set of untapped ones.
    if !effect && !untapped_only(o.get("objects").unwrap_or(&Value::Null)) {
        return Ok(None);
    }
    let before = instructions(&ins[..i])?.len();
    if instructions(&ins[..=i])?.len() != before + 1 {
        return Ok(None);
    }
    let idx = i64::try_from(before).map_err(|_| shape("this way source"))?;
    Ok(Some(with(n, EFFECT, Value::Int(idx))))
}

/// Whether the zone set `objects` holds only untapped permanents (`Not(Tapped)`
/// is one of its filter's conjuncts).
fn untapped_only(objects: &Value) -> bool {
    let f = args(objects).get("filter").unwrap_or(&Value::Null);
    super::m1_thisway::atoms(f)
        .iter()
        .any(|a| kind(a) == Some("Not") && kind(args(a)) == Some("Tapped"))
}

/// How many `key` values `v` holds, and how many of them are the duration of
/// a `CreateContinuousEffect` whose arguments `ours` accepts.
fn count(v: &Value, key: &str, ours: fn(&Value) -> bool) -> (usize, usize) {
    match v {
        Value::Obj(m) => {
            let mut t = (0, 0);
            for (name, x) in m.iter() {
                if name == key {
                    t.0 += 1;
                }
                let (a, b) = count(x, key, ours);
                t = (t.0 + a, t.1 + b);
            }
            if kind(v) == Some("CreateContinuousEffect") && ours(args(v)) {
                t.1 += 1;
            }
            t
        }
        Value::Arr(xs) => xs.iter().map(|x| count(x, key, ours)).fold((0, 0), |s, c| (s.0 + c.0, s.1 + c.1)),
        _ => (0, 0),
    }
}
