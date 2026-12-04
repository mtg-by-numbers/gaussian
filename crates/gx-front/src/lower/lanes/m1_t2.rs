//! `gx-front::lower::lanes::m1_t2`: the M1T-2 lane's lowering — an activated
//! ability's "activate only if you control ..." condition (CR 602.5b) onto
//! [`gx_ir::ability::ActCond::Controls`].
//!
//! The release writes the condition two ways: "you control N or more X" as a
//! `Controls` over a filter and a minimum, and "you control N or more
//! permanents" as a `Compare` of a `CountObjects` with a constant. Both mean
//! one thing to the engine's `leg::REQUIRES_CONTROL`: the activator controls
//! at least `n` phased-in permanents that pass a filter it counts with the
//! controller and the zone already added, and tests only a card type, a
//! subtype and a fixed power. Anything else refuses `shape:activation limits`.
//!
//! Every other limit (`activators`, `keyword`, `once`, a modifier) keeps the
//! shared lowering's refusal: this lane answers only a limits node that
//! carries a condition, and no modifier node at all.

use super::super::filter::{comparison, filter, number, scope};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, empty, is_false, kind, null, shape};
use gx_ir::ability::{ActCond, Limits};
use gx_ir::filter::{Filter, ObjRef, Prop, Relation, Zone};
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this lane lowers (joined to `lower::lowered`): none of
/// its own — the condition's node kinds (`Condition::Controls`,
/// `Condition::Compare`, `Expr::CountObjects`) already lower as a static's
/// condition, so `judge` lets the face reach the lowering this lane answers.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    limits: Some(limits),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// A count of 1 to 255, else `shape:activation limits`.
fn count(n: Option<i64>) -> Result<u8, Refusal> {
    n.and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n >= 1)
        .ok_or_else(|| shape("activation limits"))
}

/// An activated ability's [`Limits`] (CR 602.5) when it carries a
/// `condition`: the two timing booleans and the condition through [`cond`].
/// A limits node with no condition is the shared lowering's.
fn limits(l: &Value) -> Answer<Limits> {
    if null(l.get("condition")) {
        return None;
    }
    Some(limits_node(l))
}

/// [`limits`] on the node itself: the shared refusal for every limit this
/// lane does not lower.
fn limits_node(l: &Value) -> Result<Limits, Refusal> {
    if !(null(l.get("activators"))
        && null(l.get("keyword"))
        && empty(l.get("modifiers"))
        && is_false(l.get("once")))
    {
        return Err(shape("activation limits"));
    }
    Ok(Limits {
        sorcery: matches!(l.get("sorcery"), Some(Value::Bool(true))),
        once_each_turn: matches!(l.get("once_each_turn"), Some(Value::Bool(true))),
        cond: Some(cond(field(l, "condition"))?),
    })
}

/// The condition `c` as the engine's [`ActCond`].
fn cond(c: &Value) -> Result<ActCond, Refusal> {
    let a = args(c);
    match kind(c) {
        // "You control N or more <filter>" (CR 109.5, 602.5b).
        Some("Controls") => {
            if kind(field(a, "player")) != Some("AbilityController") {
                return Err(shape("activation limits"));
            }
            let n = count(field(a, "minimum").int())?;
            Ok(ActCond::Controls {
                n,
                filter: counted(filter(field(a, "filter"))?)?,
            })
        }
        // A count compared with a constant, over a zone of permanents.
        Some("Compare") => count_cond(a),
        _ => Err(shape("activation limits")),
    }
}

/// The `Compare` shape: `CountObjects(Zone{.., Permanent, Shared Battlefield})
/// GreaterOrEqual <constant>` (CR 602.5b).
fn count_cond(a: &Value) -> Result<ActCond, Refusal> {
    let t = field(a, "test");
    if kind(t) != Some("Compare") {
        return Err(shape("activation limits"));
    }
    let ta = args(t);
    if comparison(field(ta, "comparison"))? != Cmp::Ge {
        return Err(shape("activation limits"));
    }
    let Num::Fixed(v) = number(field(ta, "value"))? else {
        return Err(shape("activation limits"));
    };
    let n = count(Some(i64::from(v)))?;
    let set = args(field(a, "left"));
    if kind(set) != Some("Zone") {
        return Err(shape("activation limits"));
    }
    let za = args(set);
    if kind(za) != Some("Permanent")
        || !matches!(scope(field(za, "scope"))?, (Zone::Battlefield, None))
    {
        return Err(shape("activation limits"));
    }
    Ok(ActCond::Controls {
        n,
        filter: counted(filter(field(za, "filter"))?)?,
    })
}

/// The filter the leg counts with: the controller and "permanent" leaves are
/// the leg's own (it counts the activator's phased-in permanents), and the
/// rest is only a card type, a subtype or a fixed power test, joined by
/// `AllOf` (anything else the leg could not test).
fn counted(f: Filter) -> Result<Filter, Refusal> {
    let f = match f {
        Filter::AllOf(v) => {
            let mut kept: Vec<Filter> = v
                .into_iter()
                .filter(|x| !matches!(x, Filter::Controller(Relation::You) | Filter::Permanent))
                .collect();
            match kept.len() {
                1 => kept.pop().unwrap_or(Filter::Any),
                _ => Filter::AllOf(kept),
            }
        }
        other => other,
    };
    only_testable(&f)?;
    Ok(f)
}

/// Whether `f` holds only the leaves the `REQUIRES_CONTROL` leg tests.
fn only_testable(f: &Filter) -> Result<(), Refusal> {
    /// The leaves the leg tests; "another" is the source-exclusion atom
    /// (CR 109.2), which the leg's filter carries.
    fn leaf(x: &Filter) -> bool {
        match x {
            Filter::Type(_)
            | Filter::Subtype(_)
            | Filter::Compare(Prop::Power, Cmp::Ge, Num::Fixed(_)) => true,
            Filter::Not(inner) => matches!(**inner, Filter::SameObject(ObjRef::Source)),
            _ => false,
        }
    }
    match f {
        Filter::AllOf(v) if !v.is_empty() => {
            for x in v {
                if !leaf(x) {
                    only_testable(x)?;
                }
            }
            Ok(())
        }
        x if leaf(x) => Ok(()),
        _ => Err(shape("activation limits")),
    }
}
