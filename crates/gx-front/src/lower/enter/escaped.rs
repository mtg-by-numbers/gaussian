//! `gx-front::lower::enter::escaped`: "this escapes with counters" or an ability (CR 702.138c).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::casting::AltCost;
use gx_ir::enter::{CounterChoice, Entry};
use gx_ir::flow::Cond;
use gx_ir::value::Value as Num;

/// Whether `ev` is `Enter` of the source itself when it escaped: an `AllOf`
/// of the state `Escaped` and the source (CR 702.138b, 614.1c).
pub(super) fn entering(ev: Option<&Value>) -> bool {
    let Some(all) = ev
        .and_then(|e| e.get("Enter"))
        .and_then(|e| e.get("objects"))
        .filter(|o| kind(o) == Some("AllOf"))
        .and_then(|o| args(o).arr())
    else {
        return false;
    };
    let is_escaped = |v: &Value| kind(v) == Some("State") && args(v).str() == Some("Escaped");
    let is_source = |v: &Value| kind(v) == Some("SameObject") && kind(args(v)) == Some("Source");
    matches!(all, [a, b] if (is_escaped(a) && is_source(b)) || (is_source(a) && is_escaped(b)))
}

/// "This escapes with counters" (CR 702.138c): the counters, each amount the
/// number when the permanent's escape cost was paid, else 0, and the ability it has then.
pub(super) fn counters(e: Entry) -> Result<Entry, Refusal> {
    let plain = !e.tapped
        && e.tapped_if.is_none()
        && e.grants.is_empty()
        && e.choose.is_none()
        && e.price.is_none()
        && e.copy.is_none()
        && e.gives.is_none();
    if !plain || e.counters.is_empty() && e.either.is_none() && e.with.is_none() {
        return Err(shape("enter condition"));
    }
    let either = e.either.map(|c| CounterChoice {
        when: Some(Cond::AltCostPaid(AltCost::Escape)),
        ..c
    });
    let with = (e.with).map(|(_, a)| (Some(Cond::AltCostPaid(AltCost::Escape)), a));
    let counters = e
        .counters
        .into_iter()
        .map(|(k, n)| {
            (
                k,
                Num::When(Box::new(Cond::AltCostPaid(AltCost::Escape)), Box::new(n)),
            )
        })
        .collect();
    Ok(Entry {
        counters,
        either,
        with,
        ..Entry::default()
    })
}
