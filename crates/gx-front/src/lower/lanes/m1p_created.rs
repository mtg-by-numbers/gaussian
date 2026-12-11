//! `gx-front::lower::lanes::m1p_created`: the M1P-7 lane's lowering (CR 614.1a,
//! 614.6, 615.1a). A resolving spell's `Operation::CreateReplacement` over the
//! one object it targets, for the turn:
//!
//! - a `ZoneChange` from the battlefield to the graveyard of that object whose
//!   body is one `ModifyEvent` `SetDestination` of exile: "if that creature
//!   would die this turn, exile it instead" lowers to
//!   [`Effect::DieExileThisTurn`];
//! - a `Damage` event of that object as the recipient (kind `Combat`, or
//!   `Any`, from any source) whose body is one `ModifyEvent` `PreventDamage`:
//!   "prevent all combat damage that would be dealt to it this turn" lowers to
//!   [`Effect::PreventToObject`].
//!
//! Both need `duration` `EndOfTurn` and `limit` `UntilExpired`; every other
//! shape answers `None` and keeps today's refusal by the operation's kind.
//! The object is the `SameObject` reference, lowered through the shared
//! `obj_ref` (a target reference).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, filter, kind};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjRef, ObjSet};
use gx_ir::shield::{CreatedShield, PreventToObject};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "Operation::CreateReplacement",
    "ReplacementLimit::UntilExpired",
    "Operation::ModifyEvent",
    "ReplacementEvent::ZoneChange",
    "ReplacementEvent::Damage",
    "ReplacementEvent::Either",
    "EventChange::SetDestination",
    "EventChange::PreventDamage",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    effect: Some(effect),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// One `Operation` by its kind: a `CreateReplacement` of one of the two shapes
/// above, else `None`.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    if k != "CreateReplacement"
        || field(a, "duration").str() != Some("EndOfTurn")
        || field(a, "limit").str() != Some("UntilExpired")
    {
        return None;
    }
    let event = field(a, "event");
    if let Some(z) = event.get("ZoneChange") {
        return die_exile(z, a);
    }
    if let Some(d) = event.get("Damage") {
        return prevent(d, a);
    }
    None
}

/// The one `ModifyEvent` change the replacement's body makes, if it is
/// exactly one instruction.
fn change(a: &Value) -> Option<&Value> {
    let ins = field(a, "body")
        .get("instructions")
        .and_then(Value::arr)
        .unwrap_or(&[]);
    let [one] = ins else { return None };
    if kind(one) != Some("Effect") {
        return None;
    }
    let op = field(args(one), "operation");
    (kind(op) == Some("ModifyEvent")).then(|| field(args(op), "change"))
}

/// The object a `SameObject` filter names, lowered as a reference (CR 400.7:
/// the engine keys the row to that incarnation); `None` for any other filter.
fn same_object(f: &Value) -> Option<Result<ObjSet, Refusal>> {
    (kind(f) == Some("SameObject")).then(|| filter::obj_ref(args(f)).map(ObjSet::One))
}

/// "If it would die this turn, exile it instead" (CR 614.1a, 614.6).
fn die_exile(z: &Value, a: &Value) -> Answer<Effect> {
    if field(z, "from").str() != Some("Battlefield")
        || field(z, "to").str() != Some("Graveyard")
        || change(a)?.get("SetDestination")?.str() != Some("Exile")
    {
        return None;
    }
    Some(same_object(field(z, "objects"))?.map(Effect::DieExileThisTurn))
}

fn damage_plain(d: &Value) -> bool {
    field(d, "grouping").str() == Some("SourceRecipient")
        && field(d, "subject").str() == Some("Recipient")
}

/// "Prevent all [combat] damage that would be dealt to it this turn"
/// (CR 615.1a).
fn prevent(d: &Value, a: &Value) -> Answer<Effect> {
    if !damage_plain(d)
        || field(d, "source_kind").str() != Some("Any")
        || kind(field(d, "sources")) != Some("Any")
        || !crate::lower::replace::prevents_all(change(a)?)
    {
        return None;
    }
    let combat_only = match field(d, "kind").str() {
        // CR 510.2: combat damage only.
        Some("Combat") => true,
        Some("Any") => false,
        _ => return None,
    };
    let set = same_object(field(field(d, "recipients"), "Objects"))?;
    Some(set.map(|set| Effect::PreventToObject(Box::new(PreventToObject { set, combat_only }))))
}

/// "Prevent all [combat] damage that would be dealt to and dealt by [target
/// creature | this creature] this turn" (CR 615.1, 615.3, 510.2, 611.2c,
/// 400.7): an `Either` of two `Damage` arms over the same `SameObject(Target)`
/// or `SameObject(Source)` lowers to [`Effect::PreventToObject`] (to it) and
/// [`Effect::CreateShield`] (by it).
pub(crate) fn either(a: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    if field(a, "duration").str() != Some("EndOfTurn")
        || field(a, "limit").str() != Some("UntilExpired")
        || !crate::lower::replace::prevents_all(change(a)?)
    {
        return None;
    }
    let [x, y] = field(a, "event").get("Either")?.arr()? else {
        return None;
    };
    let (x, y) = (x.get("Damage")?, y.get("Damage")?);
    let (to, by) = match (field(x, "recipients").str(), field(y, "recipients").str()) {
        (None, Some("Any")) => (x, y),
        (Some("Any"), None) => (y, x),
        _ => return None,
    };
    let combat_only = match field(to, "kind").str() {
        Some("Combat") => true,
        Some("Any") => false,
        _ => return None,
    };
    if !damage_plain(to)
        || !damage_plain(by)
        || field(to, "kind") != field(by, "kind")
        || field(to, "source_kind").str() != Some("Any")
        || kind(field(to, "sources")) != Some("Any")
        || !matches!(field(by, "source_kind").str(), Some("Permanent" | "Any"))
    {
        return None;
    }
    let obj_of = |f: &Value| (kind(f) == Some("SameObject")).then(|| filter::obj_ref(args(f)).ok()).flatten();
    let obj = obj_of(field(field(to, "recipients"), "Objects"))?;
    if !matches!(obj, ObjRef::Target(_) | ObjRef::Source) || obj_of(field(by, "sources")) != Some(obj) {
        return None;
    }
    Some(Ok(vec![
        Effect::PreventToObject(Box::new(PreventToObject {
            set: ObjSet::One(obj),
            combat_only,
        })),
        Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::SameObject(obj),
            combat_only,
            gain_prevented: false,
        })),
    ]))
}
