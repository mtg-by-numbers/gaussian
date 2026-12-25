//! `gx-front::lower::lanes::evsubj_ref`: "that creature", the object a
//! trigger's event is about, named by an effect in the trigger's body (CR
//! 603.2, 608.2h).
//!
//! | Parser shape | IR | CR |
//! |---|---|---|
//! | `ObjectRef::EventSubject`, while the body of a single-object trigger is lowered ([`evsubj::in_body`]) | `ObjRef::EventSubject` | 603.2, 608.2h |
//! | `ObjectRef::EventSubject` anywhere else | `None`: the shared lowering's refusal | |
//!
//! | an intervening "if" on an enters trigger, `ObjectMatches(EventSubject, f)` where `f` compares the subject's power, toughness or mana value | `f` conjoined onto the event's `objects` (tested when the event occurs), and the body wrapped in an `If` that reads the same comparisons of the subject again (tested on resolution) | 603.4, 608.2h, 208.1 |
//!
//! The compiler reads the reference as the one member of the trigger's event
//! group (`routine::evmember`): a live member now, a member that left as it
//! last existed. Each compile site that takes it says so; the others keep
//! `engine:event subject`.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::triggered as shared_triggered;
use crate::lower::filter::filter as lower_filter;
use crate::lower::{args, evsubj, kind, shape};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::arith::Expr;
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the object reference, an enters trigger's intervening
/// "if" on its subject, and the census exemption for that one kind.
pub const HOOKS: Hooks = Hooks {
    obj_ref: Some(obj_ref),
    triggered: Some(triggered),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// `EventSubject` inside a single-object trigger's body.
fn obj_ref(v: &Value) -> Answer<ObjRef> {
    (kind(v) == Some("EventSubject") && evsubj::in_body()).then_some(Ok(ObjRef::EventSubject))
}

/// The filter of an intervening `ObjectMatches(EventSubject, f)` whose `f`
/// holds only comparisons of the subject's numbers, `None` for any other
/// condition.
pub(super) fn subject_filter(ii: &Value) -> Option<&Value> {
    if kind(ii) != Some("ObjectMatches")
        || kind(args(ii).get("object")?) != Some("EventSubject")
    {
        return None;
    }
    let f = args(ii).get("filter")?;
    only_properties(f).then_some(f)
}

/// Whether `f` is a `Property` node or an `AllOf` / `AnyOf` of them.
fn only_properties(f: &Value) -> bool {
    match kind(f) {
        Some("Property") => true,
        Some("AllOf" | "AnyOf") => {
            let xs = args(f).arr().unwrap_or(&[]);
            !xs.is_empty() && xs.iter().all(only_properties)
        }
        _ => false,
    }
}

/// The census exemption: the subject named by the intervening "if" this lane
/// lowers, on a trigger whose body does not name it.
fn exempt(a: &Value, k: &str) -> bool {
    k == "ObjectRef::EventSubject" && trigger_if(a).is_some()
}

/// The intervening "if" of the triggered ability `a` when it is this lane's.
fn trigger_if(a: &Value) -> Option<&Value> {
    match kind(a) {
        Some("WithPresentation") => trigger_if(args(a).get("ability")?),
        Some("Triggered") => subject_filter(args(a).get("intervening_if")?),
        _ => None,
    }
}

/// "That creature" in an intervening "if" of an enters trigger (CR 603.4):
/// tested when the creature enters, as a test on the event's objects, and
/// again on resolution with the creature as it last existed (CR 608.2h), as
/// `evolve` does (`lower::mech::kw3::kw4`).
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    let f = subject_filter(x.get("intervening_if")?)?;
    let without = Value::Obj(
        x.obj()?
            .iter()
            .map(|(k, v)| {
                let v = if k == "intervening_if" { Value::Null } else { v.clone() };
                (k.clone(), v)
            })
            .collect(),
    );
    let f = match lower_filter(f) {
        Ok(f) => f,
        Err(e) => return Some(Err(e)),
    };
    let again = match retest(&f) {
        Ok(c) => c,
        Err(e) => return Some(Err(e)),
    };
    let (event, mut body) = match shared_triggered(&without, ev) {
        Ok(Ability::Triggered { event, body }) => (event, body),
        Ok(_) => return None,
        Err(e) => return Some(Err(e)),
    };
    // Any other event (a leaves trigger's own lane) keeps its lowering.
    let TriggerEvent::ZoneChange {
        from,
        to: Zone::Battlefield,
        objects,
    } = event
    else {
        return None;
    };
    if matches!(body.effects.first(), Some(Effect::Intervening(_))) {
        return Some(Err(shape("event subject beside another intervening if")));
    }
    // Scoped wrong lowering (CR 603.4): the test on resolution is dropped.
    if !crate::toggle::on("subject-if-not-retested") {
        let effects = std::mem::take(&mut body.effects);
        body.effects = vec![Effect::If {
            cond: again,
            then: effects,
            otherwise: Vec::new(),
        }];
    }
    // Scoped wrong lowering (CR 603.4): the test when the event occurs is dropped.
    let objects = if crate::toggle::on("subject-if-not-tested-at-event") {
        objects
    } else {
        Filter::AllOf(vec![objects, f])
    };
    Some(Ok(Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from,
            to: Zone::Battlefield,
            objects,
        },
        body,
    }))
}

/// The triggered ability `a` with its body under the test `f` of the event's object, made on
/// resolution (CR 603.4) with the object as it last existed (CR 608.2h).
pub(super) fn tested_again(a: Ability, f: &Value) -> Result<Ability, crate::lower::Refusal> {
    let Ability::Triggered { event, mut body } = a else {
        return Err(shape("event subject outside a trigger"));
    };
    body.effects = vec![Effect::If {
        cond: retest(&lower_filter(f)?)?,
        then: std::mem::take(&mut body.effects),
        otherwise: Vec::new(),
    }];
    Ok(Ability::Triggered { event, body })
}

/// The resolution test of the subject filter `f`: each comparison read of the
/// one-member event group, which holds a member that left as it last existed.
fn retest(f: &Filter) -> Result<Cond, crate::lower::Refusal> {
    Ok(match f {
        Filter::Compare(p, cmp, n) => Cond::Compare(
            Num::Expr(Box::new(Expr::Sum(*p, ObjSet::EventGroup))),
            *cmp,
            n.clone(),
        ),
        Filter::AllOf(xs) => Cond::All(xs.iter().map(retest).collect::<Result<_, _>>()?),
        Filter::AnyOf(xs) => Cond::Any(xs.iter().map(retest).collect::<Result<_, _>>()?),
        _ => return Err(shape("event subject condition")),
    })
}
