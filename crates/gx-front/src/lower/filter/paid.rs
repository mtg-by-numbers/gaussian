//! `gx-front::lower::filter::paid`: the census's leave for "that card" a cost
//! moved (CR 400.7j, 608.2k). Design: [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use crate::lower::{args, kind};

/// Unpacks `CostObjects { payment, component: [part], phase, view }` into
/// `(payment, part, phase, view)` when `component` is a single `u8` index.
pub(crate) fn cost_objects(v: &Value) -> Option<(&Value, u8, &str, &str)> {
    if kind(v) != Some("CostObjects") {
        return None;
    }
    let a = args(v);
    let [part] = a.get("component")?.arr()? else {
        return None;
    };
    let k = u8::try_from(part.int()?).ok()?;
    Some((
        a.get("payment")?,
        k,
        a.get("phase")?.str()?,
        a.get("view")?.str()?,
    ))
}
