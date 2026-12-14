//! `gx-front::lower::enter::haste`: the one copy exception an entry takes, "except it has haste"
//! (CR 707.9a, 702.10a).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Refusal, args, kind, shape};
use crate::json::Value;

/// Whether the exceptions `x` of a copy are exactly "it has haste" (true) or none (false); any other
/// refuses `shape:enter copy exceptions`.
pub(super) fn only(x: Option<&Value>) -> Result<bool, Refusal> {
    let list = x
        .and_then(Value::arr)
        .ok_or_else(|| shape("enter copy exceptions"))?;
    let is_haste = |w: &Value| {
        kind(w) == Some("Keyword")
            && kind(crate::lower::ability::keyword_node(args(w))) == Some("Haste")
    };
    match list {
        [] => Ok(false),
        [e] if kind(e) == Some("AddAbilities")
            && matches!(args(e).arr(), Some([w]) if is_haste(w)) =>
        {
            Ok(true)
        }
        _ => Err(shape("enter copy exceptions")),
    }
}
