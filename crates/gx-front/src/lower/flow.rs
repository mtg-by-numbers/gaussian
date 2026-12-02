//! `gx-front::lower::flow`: the flow lowering family: conditions, "if" and "you may" instructions and intervening "if" (CR 608.2c, 608.2d, 603.4).
//!
//! An `If` instruction lowers to `Effect::If` (its condition, then its
//! `then` and `otherwise` bodies, CR 608.2c), an `Optional` one whose
//! decider is the ability's controller to `Effect::May` (608.2d), and a
//! triggered ability's intervening "if" to a leading `Effect::Intervening`
//! (603.4). A trigger event with a condition (`EventSpec::Filtered`) lowers
//! its event as any other and its condition to the same leading effect,
//! wrapped in [`Cond::OnEvent`]: tested when the event occurs, never again
//! on resolution (603.2). A condition is one of [`condition`]'s kinds;
//! every other refuses by its `Condition::` kind.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::filter::{and, comparison, filter, number, obj_ref};
use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The parser kinds this family lowers (joined to `super::lowered`).
pub const KINDS: &[&str] = &[
    "Instruction::If",
    "Instruction::Optional",
    "Condition::Compare",
    "Condition::Controls",
    "Condition::ObjectMatches",
    "Condition::Not",
    "Condition::AllOf",
    "Condition::AnyOf",
    "EventSpec::Filtered",
    "ObjectFilter::State",
    "ObjectState::Kicked",
];

/// Bumped whenever this family's lowering changes (`super::families::key`).
pub const VERSION: &str = "flow/2";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The effects of a nested `Program` (`{"instructions": [...]}`): each an
/// `Effect` instruction through `super::ability::effect`, or a flow
/// instruction through [`instruction`]. Empty is allowed: "if X, Y" has no
/// `otherwise`.
fn effects(b: &Value) -> Result<Vec<Effect>, Refusal> {
    let ins = field(b, "instructions").arr().unwrap_or(&[]);
    let mut out = Vec::with_capacity(ins.len());
    for i in ins {
        if kind(i) == Some("Effect") {
            let a = args(i);
            let op = field(a, "operation");
            if kind(op) == Some("BindValue") {
                out.push(super::arith::bind_value(a)?);
            } else {
                out.extend(super::ability::effects_of(op)?);
            }
        } else {
            let e = match instruction(i) {
                Some(r) => r?,
                None => return Err(format!("Instruction::{}", kind(i).unwrap_or("?"))),
            };
            out.push(e);
        }
    }
    Ok(out)
}

/// The effect a body instruction `i` that is not an `Effect` lowers to (an
/// `If`, an `Optional`; CR 608.2c, 608.2d), or `None` for today's
/// `Instruction::<kind>` refusal (`super::ability::body`).
pub fn instruction(i: &Value) -> Option<Result<Effect, Refusal>> {
    let a = args(i);
    match kind(i) {
        Some("If") => Some(if_effect(a)),
        // CR 608.2d: the controller chooses; another decider is not built.
        Some("Optional") => Some(if kind(field(a, "decider")) == Some("AbilityController") {
            effects(field(a, "body")).map(Effect::May)
        } else {
            Err(shape("optional decider"))
        }),
        // A for-each-player instruction: the players family, else `None`.
        _ => super::players::instruction(i),
    }
}

/// An `If` instruction's arguments `a` (CR 608.2c).
fn if_effect(a: &Value) -> Result<Effect, Refusal> {
    Ok(Effect::If {
        cond: condition(field(a, "condition"))?,
        then: effects(field(a, "then"))?,
        otherwise: effects(field(a, "otherwise"))?,
    })
}

/// The leading `Effect::Intervening` a triggered ability's non-null
/// `intervening_if` condition `c` lowers to (CR 603.4), or `None` for
/// today's `shape:intervening if` refusal (`super::ability::triggered`).
pub fn intervening(c: &Value) -> Option<Result<Effect, Refusal>> {
    Some(condition(c).map(Effect::Intervening))
}

/// A `Filtered` trigger event `ev` (`{"Filtered": {"condition", "event"}}`):
/// the inner event and the leading effect its condition lowers to (CR
/// 603.2), or `None` for any other event.
pub fn filtered(ev: &Value) -> Option<Result<(&Value, Effect), Refusal>> {
    let f = ev.get("Filtered")?;
    Some(condition(field(f, "condition")).map(|c| {
        (
            field(f, "event"),
            Effect::Intervening(Cond::OnEvent(Box::new(c))),
        )
    }))
}

/// Refuses a condition that tests the source on a trigger whose event
/// moves its subject off the battlefield (CR 603.10a): the source may be
/// gone when the ability resolves, and an object test on a gone object
/// fails (608.2b), where the card means the object as it last existed
/// (608.2h). `effects` is the lowered body, the leading effect included.
pub fn check_event(event: &TriggerEvent, effects: &[Effect]) -> Result<(), Refusal> {
    let back = match event {
        // To the graveyard compiles to `On::ToGraveyard`, a look-back too.
        TriggerEvent::ZoneChange { from, to, .. } => {
            *from == Some(Zone::Battlefield) || *to == Zone::Graveyard
        }
        TriggerEvent::Leaves(_) => true,
        TriggerEvent::Batch(inner) => return check_event(inner, effects),
        _ => false,
    };
    if back && effects.iter().any(tests_source) {
        return Err(shape("source test on a look-back trigger"));
    }
    Ok(())
}

/// Whether `e` (or an effect nested in it) tests the source in a condition.
fn tests_source(e: &Effect) -> bool {
    fn cond(c: &Cond) -> bool {
        match c {
            Cond::Is(ObjRef::Source, _) | Cond::Kicked => true,
            Cond::Is(..) | Cond::Compare(..) => false,
            // Tested only when the event occurs, while the source exists.
            Cond::OnEvent(_) => false,
            Cond::Paid(_) => false,
            Cond::Not(x) => cond(x),
            Cond::All(v) | Cond::Any(v) => v.iter().any(cond),
        }
    }
    match e {
        Effect::If {
            cond: c,
            then,
            otherwise,
        } => cond(c) || then.iter().chain(otherwise).any(tests_source),
        Effect::May(v) => v.iter().any(tests_source),
        Effect::Intervening(c) => cond(c),
        _ => false,
    }
}

/// One `Condition` (CR 608.2c, 603.4): a comparison of two numbers, "you
/// control N or more X", an object matching a filter, or `Not`, `AllOf`,
/// `AnyOf` of those; any other refuses by its `Condition::` kind.
pub fn condition(c: &Value) -> Result<Cond, Refusal> {
    let a = args(c);
    let all = |v: &Value| -> Result<Vec<Cond>, Refusal> {
        v.arr().unwrap_or(&[]).iter().map(condition).collect()
    };
    Ok(match kind(c) {
        Some("Compare") => {
            let t = field(a, "test");
            if kind(t) != Some("Compare") {
                return Err(format!("NumberTest::{}", kind(t).unwrap_or("?")));
            }
            let ta = args(t);
            Cond::Compare(
                number(field(a, "left"))?,
                comparison(field(ta, "comparison"))?,
                number(field(ta, "value"))?,
            )
        }
        // "You control N or more X" (CR 109.5): the count of permanents
        // you control passing the filter, at least `minimum`.
        Some("Controls") => {
            if kind(field(a, "player")) != Some("AbilityController") {
                return Err(shape("controls player"));
            }
            let n = field(a, "minimum")
                .int()
                .and_then(|n| i32::try_from(n).ok())
                .ok_or_else(|| shape("controls minimum"))?;
            let f = and(
                and(Filter::Permanent, filter(field(a, "filter"))?),
                Filter::Controller(Relation::You),
            );
            let set = ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: f,
            };
            Cond::Compare(Num::Count(Box::new(set)), Cmp::Ge, Num::Fixed(n))
        }
        Some("ObjectMatches") => {
            let o = field(a, "object");
            let f = field(a, "filter");
            if kind(o) == Some("Source") {
                if kind(f) == Some("State") && args(f).str() == Some("Kicked") {
                    return Ok(Cond::Kicked);
                }
                if kind(f) == Some("Not") {
                    let inner = args(f);
                    if kind(inner) == Some("State") && args(inner).str() == Some("Kicked") {
                        return Ok(Cond::Not(Box::new(Cond::Kicked)));
                    }
                }
            }
            Cond::Is(obj_ref(o)?, filter(f)?)
        }
        Some("Not") => Cond::Not(Box::new(condition(a)?)),
        Some("AllOf") => Cond::All(all(a)?),
        Some("AnyOf") => Cond::Any(all(a)?),
        // A payment or what a player did: the pay family, else today's refusal.
        other => {
            return super::pay::cond(c)
                .unwrap_or_else(|| Err(format!("Condition::{}", other.unwrap_or("?"))));
        }
    })
}
