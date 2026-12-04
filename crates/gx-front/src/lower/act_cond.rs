//! `gx-front::lower::act_cond`: an activated ability's activation condition
//! (CR 602.5b) onto [`gx_ir::ability::ActCond`].
//!
//! The release writes the condition two ways: "you control N or more X" as a
//! `Controls` over a filter and a minimum, and "you control N or more
//! permanents" as a `Compare` of a `CountObjects` with a constant. Both mean
//! one thing to the engine's `leg::REQUIRES_CONTROL`: the activator controls
//! at least `n` phased-in permanents that pass a filter it counts with the
//! controller and the zone already added, and tests only a card type, a
//! subtype and a fixed power. Anything else refuses `shape:activation limits`.
//!
//! Every other limit (`activators`, `keyword`, `modifiers`, `once`) keeps its
//! refusal: only the two shapes below and null lower.

use super::filter::{comparison, filter, number, scope};
use super::{Refusal, args, is_false, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::{ActCond, Limits};
use gx_ir::filter::{Filter, ObjRef, Prop, Relation, Zone};
use gx_ir::value::{Cmp, Value as Num};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An activated ability's [`Limits`] (CR 602.5): the two timing booleans, and
/// its activation `condition` through [`cond`] when present. A condition the
/// engine leg cannot test refuses, as every other limit does.
pub(super) fn limits(l: Option<&Value>) -> Result<Limits, Refusal> {
    let l = l.unwrap_or(&Value::Null);
    if !(null(l.get("activators")) && null(l.get("keyword")) && is_false(l.get("once"))) {
        return Err(shape("activation limits"));
    }
    let cond = match l.get("condition") {
        Some(c) if !c.is_null() => Some(cond(c)?),
        _ => None,
    };
    Ok(Limits {
        sorcery: matches!(l.get("sorcery"), Some(Value::Bool(true))),
        once_each_turn: matches!(l.get("once_each_turn"), Some(Value::Bool(true))),
        cond,
    })
}

/// A count of 1 to 255, else `shape:activation limits`.
fn count(n: Option<i64>) -> Result<u8, Refusal> {
    n.and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n >= 1)
        .ok_or_else(|| shape("activation limits"))
}

/// The condition `c` as the engine's [`ActCond`].
pub fn cond(c: &Value) -> Result<ActCond, Refusal> {
    let a = args(c);
    match kind(c) {
        // "You control N or more <filter>" (CR 109.5, 602.5b).
        Some("Controls") => {
            if kind(field(a, "player")) != Some("AbilityController") {
                return Err(shape("activation limits"));
            }
            let n = count(field(a, "minimum").int())?;
            let f = filter(field(a, "filter"))?;
            Ok(ActCond::Controls {
                n,
                filter: counted(f)?,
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
    let f = filter(field(za, "filter"))?;
    Ok(ActCond::Controls {
        n,
        filter: counted(f)?,
    })
}

/// The filter the leg counts with: the controller and "permanent" leaves are
/// the leg's own (it counts the activator's phased-in permanents), and the
/// rest is only a card type, a subtype or a fixed power test, joined by
/// `AllOf` (anything else the leg could not test).
pub(super) fn counted(f: Filter) -> Result<Filter, Refusal> {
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
