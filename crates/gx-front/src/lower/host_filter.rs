//! The host of an attachment named by a set of permanents (CR 301.5, 303.4):
//! "Aura attached to a creature you control" lowers to
//! [`Filter::AttachedToMatching`] over the host's own filter.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use gx_ir::filter::{Filter, Zone};

use super::filter::{and, filter, object_kind, scope};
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
