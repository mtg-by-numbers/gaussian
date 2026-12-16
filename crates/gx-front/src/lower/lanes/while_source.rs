//! `gx-front::lower::lanes::while_source`: a continuous effect for as long as
//! its source stays on the battlefield (CR 611.2b, 400.7).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `CreateContinuousEffect { duration: WhileOnBattlefield(Source), .. }` | `Continuous { duration: WhileSourceOnBattlefield, .. }` | 611.2b |
//! | `CreateContinuousEffect { duration: WhileControlled(Source, AbilityController), .. }` | `Continuous { duration: WhileYouControlSource, .. }` | 611.2b, 800.4a |
//! | `CreateContinuousEffect { duration: WhileMatches { Source, Tapped }, .. }` | `Continuous { duration: WhileSourceTapped, .. }` | 611.2b |
//! | `SetTapped(Zone)` then `CreateContinuousEffect` on `Transition { Before, r }` | `ObjSet::Moved(i)` of the tapped zone set | 608.2c, 611.2c |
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
use crate::lower::effects::{while_source, while_source_tapped, while_you_control_source};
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
        "Duration::WhileOnBattlefield" => ("WhileOnBattlefield", while_source),
        "Duration::WhileControlled" => ("WhileControlled", while_you_control_source),
        "Duration::WhileMatches" => ("WhileMatches", while_source_tapped),
        _ => return false,
    };
    let (all, own) = count(a, key, ours);
    own > 0 && all == own
}

/// `n` when it is `Transition { phase: Before, result: r }` read by a
/// `CreateContinuousEffect` (not a next-untap-step effect) and `r` names an
/// earlier `SetTapped` of a battlefield zone set that lowers to one effect:
/// the node marked with that effect's index (CR 608.2c, 611.2c).
pub(super) fn tapped_ref(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let op_j = args(&ins[j]).get("operation").unwrap_or(&Value::Null);
    if kind(n) != Some("Transition")
        || n.get(EFFECT).is_some()
        || kind(op_j) != Some("CreateContinuousEffect")
        || crate::lower::untap_next::lasts_to_next_untap(args(op_j))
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
    let before = instructions(&ins[..i])?.len();
    if instructions(&ins[..=i])?.len() != before + 1 {
        return Ok(None);
    }
    let idx = i64::try_from(before).map_err(|_| shape("this way source"))?;
    Ok(Some(with(n, EFFECT, Value::Int(idx))))
}

/// How many `key` values `v` holds, and how many of them are the duration of
/// a `CreateContinuousEffect` that `ours` accepts.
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
            if kind(v) == Some("CreateContinuousEffect")
                && args(v).get("duration").is_some_and(ours)
            {
                t.1 += 1;
            }
            t
        }
        Value::Arr(xs) => xs.iter().map(|x| count(x, key, ours)).fold((0, 0), |s, c| (s.0 + c.0, s.1 + c.1)),
        _ => (0, 0),
    }
}
