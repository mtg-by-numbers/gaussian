//! `gx-front::lower::ability::once`: "this ability triggers only once each turn" and "triggers only once" (CR 603.2h).

use super::field;
use crate::json::Value;
use crate::lower::null;
use gx_ir::ability::{Ability, TriggerEvent};

/// How long the limit of one time holds.
#[derive(Clone, Copy)]
pub(super) enum Limit {
    /// Until the turn ends.
    Turn,
    /// As long as its source is the object it is (CR 400.7).
    Ever,
}

/// The arguments of the triggered ability `x` without its limit of one time, and that limit; `None` when
/// it has another limit or none.
pub(super) fn without_limit(x: &Value) -> Option<(Value, Limit)> {
    let l = field(x, "limits");
    let one = |k: &str| l.get(k).and_then(Value::int) == Some(1);
    let limit = if one("per_turn") && null(l.get("total")) {
        Limit::Turn
    } else if one("total") && null(l.get("per_turn")) {
        // Wrong lowering (CR 603.2h): "only once" is read as "only once each turn".
        match crate::toggle::on("once-ever-is-each-turn") {
            true => Limit::Turn,
            false => Limit::Ever,
        }
    } else {
        return None;
    };
    let mut x = x.clone();
    if let Value::Obj(members) = &mut x {
        members.retain(|(k, _)| k != "limits");
    }
    Some((x, limit))
}

/// The triggered ability `a` with that limit on its event: its own mark, never "the first time each
/// turn" ([`TriggerEvent::NthEachTurn`] with one).
pub(super) fn limited(a: Ability, limit: Limit) -> Ability {
    match a {
        Ability::Triggered { event, body } => Ability::Triggered {
            event: match limit {
                Limit::Turn => TriggerEvent::OnceEachTurn(Box::new(event)),
                Limit::Ever => TriggerEvent::OnceEver(Box::new(event)),
            },
            body,
        },
        other => other,
    }
}
