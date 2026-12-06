//! `lower::statics::gate`: "as long as you control a [filter]" (CR 611.3a,
//! 109.4) past one card type or a commander: a `Controls` condition whose
//! filter is a subtype, a colour, "another", a token or any mix of them
//! becomes `StaticCond::ControlsWhere` over the permanents its controller
//! controls. A filter part the shared filter lowering does not read keeps
//! that part's refusal; what the layer walk cannot count is decided by
//! `gx-compile::statics::gate`.

use super::super::Refusal;
use super::super::filter::{and, filter};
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
