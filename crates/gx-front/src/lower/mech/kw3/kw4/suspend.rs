//! Suspend (CR 702.62a) as `Keyword::Suspend(n, cost)`: a constant number
//! of time counters from 1 to 255 and one mana cost with no `{X}`. Any other
//! form (suspend X, a non-mana cost) refuses `engine:mechanic Suspend`.
//! `gx-compile::mech` records it for the engine's special action and
//! triggers (`gx-core::control::special::suspend`, `gx-core::trigger::suspend`).

use crate::json::Value;
use crate::lower::ability::cost;
use crate::lower::{args, kind, null};
use gx_ir::ability::Ability;
use gx_ir::cost::CostPart;
use gx_ir::keyword::Keyword;

/// CR 702.62a: "Suspend N—[cost]", N a constant and the cost a mana cost.
pub(super) fn lower(x: &Value) -> Option<Ability> {
    if !null(x.get("filter")) {
        return None;
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| u8::try_from(v).ok())
        .filter(|&v| v > 0)?;
    let c = cost(x.get("cost").unwrap_or(&Value::Null)).ok()?;
    match c.parts.as_slice() {
        [CostPart::Mana(m)] if m.x == 0 => Some(Ability::Keyword(Keyword::Suspend(n, *m))),
        _ => None,
    }
}
