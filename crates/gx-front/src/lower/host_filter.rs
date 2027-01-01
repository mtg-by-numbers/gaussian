//! The host of an attachment named by a set of permanents (CR 301.5, 303.4):
//! "Aura attached to a creature you control" lowers to
//! [`Filter::AttachedToMatching`] over the host's own filter.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use gx_ir::filter::{Filter, ObjRef, Zone};

use super::filter::{and, filter, obj_ref, object_kind, scope, target_index};
use super::{Refusal, args, kind, shape};
use crate::json::Value;

/// Lowers the set of `InSet(Zone{..})`: only a shared battlefield set of
/// permanents is a host filter (a player or another zone refuses).
pub(super) fn lower(set: &Value) -> Result<Filter, Refusal> {
    if kind(set) != Some("Zone") {
        return Err(shape("attached to"));
    }
    let a = args(set);
    let (zone, players) = scope(a.get("scope").unwrap_or(&Value::Null))?;
    if zone != Zone::Battlefield || players.is_some() {
        return Err(shape("attached to"));
    }
    let k = object_kind(a.get("kind").unwrap_or(&Value::Null))?;
    let f = filter(a.get("filter").unwrap_or(&Value::Null))?;
    Ok(Filter::AttachedToMatching(Box::new(and(k, f))))
}

/// Permanents attached to the source, a target, a named object or a matching host (CR 301.5, 303.4, 608.2c).
pub(super) fn attached_to(v: &Value) -> Result<Filter, Refusal> {
    let target = if kind(v) == Some("SameObject") {
        args(v)
    } else {
        v
    };
    let obj = match kind(target) {
        Some("Source") => ObjRef::Source,
        Some("Target") => ObjRef::Target(target_index(args(target))?),
        // CR 301.5, 303.4: what else is attached to the source's own host.
        Some("AttachedTo") if kind(args(target)) == Some("Source") => ObjRef::AttachedToSource,
        Some("InSet") => return lower(args(target)),
        // CR 509.3a, 603.2: the block pair's other creature; CR 608.2h, 303.4: the
        // source's host now or last known; CR 603.2, 603.7c: the object the trigger's event is about,
        // or that a delayed one holds. Any other object stays refused.
        Some("BlockPair" | "AttachedToCurrentOrLastKnown" | "EventSubject") => {
            match obj_ref(target)? {
                o @ (ObjRef::EventSubject | ObjRef::AttachedToSourceLki | ObjRef::Source) => o,
                _ => return Err(shape("attached to")),
            }
        }
        _ => return Err(shape("attached to")),
    };
    Ok(Filter::AttachedTo(obj))
}
