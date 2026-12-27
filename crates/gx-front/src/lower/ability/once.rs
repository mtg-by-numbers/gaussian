//! `gx-front::lower::ability::once`: "this ability triggers only once each turn" (CR 603.2h).

use super::field;
use crate::json::Value;
use crate::lower::null;
use gx_ir::ability::{Ability, TriggerEvent};

/// The arguments of the triggered ability `x` without its limit of one time each turn, `None` when
/// it has another limit or none.
pub(super) fn without_limit(x: &Value) -> Option<Value> {
    let l = field(x, "limits");
    if l.get("per_turn").and_then(Value::int) != Some(1) || !null(l.get("total")) {
        return None;
    }
    let mut x = x.clone();
    if let Value::Obj(members) = &mut x {
        members.retain(|(k, _)| k != "limits");
    }
    Some(x)
}

/// The triggered ability `a` with that limit on its event: its own mark, never "the first time each
/// turn" ([`TriggerEvent::NthEachTurn`] with one).
pub(super) fn limited(a: Ability) -> Ability {
    match a {
        Ability::Triggered { event, body } => Ability::Triggered {
            event: TriggerEvent::OnceEachTurn(Box::new(event)),
            body,
        },
        other => other,
    }
}
