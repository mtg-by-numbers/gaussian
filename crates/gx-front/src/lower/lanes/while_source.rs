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
//! lowered; the kind is in `lower::kinds::LOWERED` and each of those
//! containers is for its own reader to refuse.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::Hooks;
use super::m1_thisway::{EFFECT, Swap, with};
use crate::json::Value;
use crate::lower::{args, kind, results};

/// The parser kinds this lane lowers: none of its own (the kind is shared).
pub const KINDS: &[&str] = &[];

/// No hook: `m1_thisway` calls [`tapped_ref`] by name; the lowering is shared.
pub const HOOKS: Hooks = Hooks::NONE;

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
    Ok(results::index(&ins[..i], &ins[..=i])?.map(|idx| with(n, EFFECT, Value::Int(idx))))
}

/// Whether the zone set `objects` holds only untapped permanents (`Not(Tapped)`
/// is one of its filter's conjuncts).
fn untapped_only(objects: &Value) -> bool {
    let f = args(objects).get("filter").unwrap_or(&Value::Null);
    super::m1_thisway::atoms(f)
        .iter()
        .any(|a| kind(a) == Some("Not") && kind(args(a)) == Some("Tapped"))
}

