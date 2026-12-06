//! `lower::statics::gate`: "as long as you control a [filter]" (CR 611.3a,
//! 109.4) past one card type or a commander: a `Controls` condition whose
//! filter is a subtype, a colour, "another", a token or any mix of them
//! becomes `StaticCond::ControlsWhere` over the permanents its controller
//! controls. A filter part the shared filter lowering does not read keeps
//! that part's refusal; what the layer walk cannot count is decided by
//! `gx-compile::statics::gate`.

use super::super::filter::{and, filter};
use super::super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::filter::{Filter, Relation};
use gx_ir::statics::StaticCond;

/// The gate over the permanents its controller controls that pass `f`, at
/// least `n` of them (CR 611.3a, 109.4).
pub(super) fn controls_where(f: &Value, n: u8) -> Result<StaticCond, Refusal> {
    let counted = and(
        and(Filter::Permanent, filter(f)?),
        Filter::Controller(Relation::You),
    );
    Ok(StaticCond::ControlsWhere {
        filter: Box::new(counted),
        n,
    })
}

/// "As long as `n` or more [cards] are in your graveyard" (CR 611.3a, 404.1):
/// a `CountObjects` over the cards in the ability controller's own graveyard
/// becomes `StaticCond::YardAtLeast` over the cards its filter accepts.
/// `None` when `v` counts any other set (the caller keeps its own reading);
/// a graveyard count with a key this lowering does not read refuses
/// `shape:static count`, and a filter part the shared filter lowering does
/// not read keeps that part's refusal.
pub(super) fn yard_at_least(v: &Value, n: u8) -> Option<Result<StaticCond, Refusal>> {
    let set = args(v);
    let a = args(set);
    let scope = a.get("scope")?.get("Players")?;
    if kind(set) != Some("Zone") || scope.get("zone").and_then(Value::str) != Some("Graveyard") {
        return None;
    }
    let players = scope.get("players").unwrap_or(&Value::Null);
    let yours = kind(players) == Some("One") && kind(args(players)) == Some("AbilityController");
    if !yours
        || !super::keys_are(a, &["filter", "kind", "scope"])
        || !super::keys_are(scope, &["players", "zone"])
        || a.get("kind").and_then(Value::str) != Some("Card")
    {
        return Some(Err(shape("static count")));
    }
    let f = a.get("filter").unwrap_or(&Value::Null);
    Some(filter(f).map(|filter| StaticCond::YardAtLeast {
        filter: Box::new(filter),
        n,
    }))
}
