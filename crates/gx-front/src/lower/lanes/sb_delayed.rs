//! `gx-front::lower::lanes::sb_delayed`: a delayed triggered ability created
//! as an ability resolves and lasting until end of turn (CR 603.7a, 603.7b),
//! a reason the single-blocker census ranked (sb-run7).
//!
//! | Instruction | Lowers to |
//! |---|---|
//! | `CreateTrigger { duration: EndOfTurn, event, body, once, .. }` | [`Effect::DelayedTrigger`] of the event and body a printed triggered ability of the same shape lowers to |
//!
//! A token made when that creature dies this turn, a draw whenever a creature of
//! yours dies until end of turn, a draw whenever you cast a creature spell
//! this turn. The event names the creating
//! ability's target through one `SameObject(Target)` (the event's object, or a
//! member of its top-level `AllOf`): that member is taken out of the event and
//! kept as [`DelayedTrigger::subject`] (CR 603.7c: the trigger follows that
//! object). Any other duration (the next end step, an indefinite one), a body
//! that reads the creating ability's targets, a second target reference in
//! the event, or one in a place the event does not name its object keeps the
//! refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::{Ability, DelayedTrigger};
use gx_ir::effect::Effect;

/// The parser kinds this lane lowers.
pub const KINDS: &[&str] = &["Operation::CreateTrigger"];

/// This lane's hooks: the instruction.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `v` is `SameObject(Target(..))`.
fn same_target(v: &Value) -> bool {
    kind(v) == Some("SameObject") && kind(args(v)) == Some("Target")
}

/// How many `Target` references `v` holds anywhere.
fn targets_in(v: &Value) -> usize {
    match v {
        Value::Arr(xs) => xs.iter().map(targets_in).sum(),
        Value::Obj(kv) => {
            usize::from(kind(v) == Some("Target"))
                + kv.iter().map(|(_, x)| targets_in(x)).sum::<usize>()
        }
        _ => 0,
    }
}

/// `v` with member `k` of its object replaced by `x`.
fn with(v: &Value, k: &str, x: Value) -> Value {
    match v {
        Value::Obj(kv) => Value::Obj(
            kv.iter()
                .map(|(n, y)| (n.clone(), if n == k { x.clone() } else { y.clone() }))
                .collect(),
        ),
        _ => v.clone(),
    }
}

/// The object filter `objects` without its one `SameObject(Target)`, and
/// that target's index: the filter itself becomes `Any`, a member of its
/// top-level `AllOf` is dropped. `None` for any other place.
fn split_objects(objects: &Value) -> Option<Result<(Value, u8), Refusal>> {
    let any = || Value::Obj(vec![("kind".to_owned(), Value::Str("Any".to_owned()))]);
    if same_target(objects) {
        return Some(crate::lower::filter::target_index(args(args(objects))).map(|i| (any(), i)));
    }
    if kind(objects) != Some("AllOf") {
        return None;
    }
    let members = args(objects).arr()?;
    let (hits, rest): (Vec<&Value>, Vec<&Value>) = members.iter().partition(|m| same_target(m));
    let [hit] = hits.as_slice() else {
        return None;
    };
    let i = match crate::lower::filter::target_index(args(args(hit))) {
        Ok(i) => i,
        Err(e) => return Some(Err(e)),
    };
    let left = match rest.as_slice() {
        [] => any(),
        [one] => (*one).clone(),
        _ => with(
            objects,
            "args",
            Value::Arr(rest.into_iter().cloned().collect()),
        ),
    };
    Some(Ok((left, i)))
}

/// The event `ev` without the creating ability's target and that target's
/// index (`None` when it names none): only an object event's `objects`
/// (a zone change, an object or player event) or a damage event's `sources`
/// may name it, and an `AnyOf` of such events only the one target in each.
pub(super) fn split_event(ev: &Value) -> Result<(Value, Option<u8>), Refusal> {
    let n = targets_in(ev);
    if n == 0 {
        return Ok((ev.clone(), None));
    }
    let refused = || shape("delayed trigger event target");
    let Some((name, inner)) = ev.obj().and_then(|kv| match kv {
        [(name, inner)] => Some((name.as_str(), inner)),
        _ => None,
    }) else {
        return Err(refused());
    };
    // CR 603.7c: each member of "A or B" names the same object (the card says
    // "that creature" of both), so the trigger follows it either way.
    if name == "AnyOf" {
        let members = inner.arr().filter(|m| m.len() == n).ok_or_else(refused)?;
        let mut out = Vec::with_capacity(members.len());
        let mut index = None;
        for m in members {
            let (clean, i) = split_event(m)?;
            if i.is_none() || (index.is_some() && index != i) {
                return Err(refused());
            }
            index = i;
            out.push(clean);
        }
        return Ok((Value::Obj(vec![(name.to_owned(), Value::Arr(out))]), index));
    }
    // CR 510.2, 120.3: the damage's source is the event's object.
    let place = match name {
        "ZoneChange" | "Object" | "Player" => "objects",
        "Damage" => "sources",
        _ => return Err(refused()),
    };
    if n != 1 {
        return Err(refused());
    }
    let (objects, i) = split_objects(at(inner, place)).ok_or_else(refused)??;
    let inner = with(inner, place, objects);
    Ok((Value::Obj(vec![(name.to_owned(), inner)]), Some(i)))
}

/// `CreateTrigger` lasting until end of turn.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == "CreateTrigger").then(|| lower(a))
}

/// A repeating `CreateTrigger` whose event is "A or B": one delayed trigger for
/// each alternative, with the one body and the one followed object (CR 603.2,
/// 603.2c, 603.7c). The alternatives must be provably disjoint, so one
/// occurrence triggers one of them (`anyof::overlap`); a `once` trigger would
/// have each alternative fire once, so it is not split. `None` for any other event.
pub(crate) fn any_of(a: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let ev = at(a, "event");
    let once = matches!(at(a, "once"), Value::Bool(true));
    if once || !matches!(ev.obj(), Some([(k, Value::Arr(_))]) if k == "AnyOf") {
        return None;
    }
    Some(split_any_of(a, ev))
}

fn split_any_of(a: &Value, ev: &Value) -> Result<Vec<Effect>, Refusal> {
    let (clean, subject) = split_event(ev)?;
    let alts = clean.obj().and_then(|kv| kv.first()).and_then(|(_, v)| v.arr());
    let effects = alts
        .unwrap_or(&[])
        .iter()
        .map(|m| lower_event(a, m, subject))
        .collect::<Result<Vec<_>, _>>()?;
    let events: Vec<_> = effects
        .iter()
        .filter_map(|e| match e {
            Effect::DelayedTrigger(d) => Some(&d.event),
            _ => None,
        })
        .collect();
    for (i, x) in events.iter().enumerate() {
        if events.iter().skip(i + 1).any(|y| crate::lower::anyof::overlap(x, y)) {
            return Err(shape("any of overlap"));
        }
    }
    Ok(effects)
}

fn lower(a: &Value) -> Result<Effect, Refusal> {
    let (event, subject) = split_event(at(a, "event"))?;
    lower_event(a, &event, subject)
}

/// The delayed trigger of `a` for the one `event`, which follows target `subject`.
fn lower_event(a: &Value, event: &Value, subject: Option<u8>) -> Result<Effect, Refusal> {
    let dur = at(a, "duration").str();
    let until_turn = crate::lower::effects::your_next_turn(at(a, "duration"));
    let once = match at(a, "once") {
        Value::Bool(b) => *b,
        _ => return Err(shape("delayed trigger once")),
    };
    let next = match (dur, once) {
        (Some("EndOfTurn"), _) => false,
        // CR 603.10d, 603.7b: an indefinite one-shot trigger ("when you lose
        // control of it") waits without an end-of-turn expiry (`next: true`);
        // checked below to be a control-change event.
        (Some("Indefinite"), true) => true,
        // CR 611.2a, 603.7: "until your next turn" repeats until that turn begins
        // (`next` without `once`, the compile's `UNTIL_TURN`).
        (_, false) if until_turn => true,
        _ => return Err(shape("delayed trigger duration")),
    };
    if until_turn && subject.is_some() {
        return Err(shape("delayed trigger duration"));
    }
    let own = at(at(a, "announcement"), "targets")
        .arr()
        .map_or(0, <[Value]>::len);
    // CR 603.7c: the creating ability's targets are not the trigger's; only
    // the event may name one (as its subject), and a body that reads any
    // target is refused unless the trigger has its own targets and the event
    // names none.
    let reads = targets_in(at(a, "body")) + targets_in(at(a, "intervening_if"));
    if reads != 0 && (own == 0 || subject.is_some()) {
        return Err(shape("delayed trigger reads the creating targets"));
    }
    let x = with(a, "event", event.clone());
    match crate::lower::ability::triggered(&x, event)? {
        Ability::Triggered { event, body } => {
            if next && once && !matches!(event, gx_ir::ability::TriggerEvent::ControlChange { .. }) {
                return Err(shape("delayed trigger duration"));
            }
            Ok(Effect::DelayedTrigger(Box::new(DelayedTrigger {
                event,
                body,
                subject,
                once,
                next,
                hold: None,
                player: None,
            })))
        }
        _ => Err(shape("delayed trigger ability")),
    }
}
