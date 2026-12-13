//! `gx-front::lower::owners`: "each player gains control of all [permanents]
//! they own" (CR 613.1b, 611.2c, 108.3).
//!
//! The parser reads it as a loop over all players whose one instruction is an
//! indefinite, snapshot continuous effect on the permanents the loop's player
//! owns, with that player as their new controller. That one shape lowers to
//! [`Effect::OwnersGainControl`] (the permanents' own filter, without the
//! owner); the loop's binding must be the owner and the controller both. Any
//! other body, a set that does not name its owner by the binding, or a
//! change other than the control one is not this shape and keeps its own
//! refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md#set-registers).

use super::{Refusal, args, kind};
use crate::json::Value;
use gx_ir::effect::Effect;

/// The effect a `ForEachPlayer`'s arguments `a` lower to when they are the
/// owners' regain of control, or `None` for any other loop.
pub fn regain(a: &Value) -> Option<Result<Effect, Refusal>> {
    let bind = a.get("binding")?.int()?;
    let is = |v: &Value, k: &str| kind(v) == Some(k);
    if !is(a.get("players")?, "All")
        || !a.get("starting_with").is_none_or(Value::is_null)
        || matches!(a.get("in_chosen_direction"), Some(Value::Bool(true)))
    {
        return None;
    }
    let [step] = a.get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    let op = args(step).get("operation")?;
    if !is(step, "Effect") || !is(op, "CreateContinuousEffect") {
        return None;
    }
    let op = args(op);
    let [change] = op.get("changes")?.arr()? else {
        return None;
    };
    let bound = |v: &Value| is(v, "Bound") && args(v).int() == Some(bind);
    if !is(change, "SetController")
        || !bound(args(change))
        || op.get("duration")?.str() != Some("Indefinite")
        || op.get("evaluation")?.str() != Some("Snapshot")
        || !is(op.get("source")?, "Source")
    {
        return None;
    }
    let zone = op.get("affected")?.get("Objects")?;
    let z = args(zone);
    if !is(zone, "Zone")
        || z.get("scope")?.get("Shared")?.str() != Some("Battlefield")
        || !is(z.get("filter")?, "AllOf")
    {
        return None;
    }
    // The one conjunct "owned by the loop's player", taken out.
    let owned_by = |v: &Value| is(v, "OwnedBy") && is(args(v), "One") && bound(args(args(v)));
    let parts = args(z.get("filter")?).arr()?;
    if parts.iter().filter(|v| owned_by(v)).count() != 1 {
        return None;
    }
    let mut rest = parts.iter().filter(|v| !owned_by(v));
    let lowered = super::filter::object_kind(z.get("kind")?)
        .and_then(|k| {
            rest.try_fold(k, |acc, v| {
                Ok(super::filter::and(acc, super::filter::filter(v)?))
            })
        })
        .map(Effect::OwnersGainControl);
    Some(lowered)
}
