//! `lower::statics::object`: a static's `ObjectMatches` condition (CR 611.3a).
//! The source's own state (untapped, CR 110.5; attacking, CR 506.4) and the
//! characteristics of the object the source is attached to (an enchanted
//! creature that is red, an equipped creature that is legendary, CR 303.4,
//! 301.5), which lower to
//! `StaticCond::HostMatches` over the host's filter; any other test of the
//! source itself (a count of four or more counters on it) lowers to
//! `StaticCond::SourceMatches`.

use super::super::filter::filter;
use super::super::{Refusal, args, kind};
use super::cond_keys;
use crate::json::Value;
use gx_ir::statics::StaticCond;

/// The condition the arguments `a` of an `ObjectMatches` lower to, `None` for
/// a shape no reading here covers (the caller keeps the kind refusal). A
/// filter part the shared filter lowering does not read keeps that part's
/// refusal.
pub(super) fn matches(a: &Value) -> Result<Option<StaticCond>, Refusal> {
    cond_keys(a, &["object", "filter"])?;
    let f = a.get("filter").unwrap_or(&Value::Null);
    let o = a.get("object").unwrap_or(&Value::Null);
    let source = kind(o) == Some("Source");
    if source && kind(f) == Some("Not") && kind(args(f)) == Some("Tapped") {
        return Ok(Some(StaticCond::SourceUntapped));
    }
    if source && kind(f) == Some("Attacking") {
        return Ok(Some(StaticCond::SourceAttacking));
    }
    // CR 506.6: attacking a player alone.
    if source && kind(f) == Some("State") && args(f).str() == Some("AttackingAlone") {
        return Ok(Some(StaticCond::SourceAttackingAlone));
    }
    // CR 506.6, 303.4: the host of the static's source attacking alone.
    if kind(o) == Some("AttachedTo")
        && kind(args(o)) == Some("Source")
        && kind(f) == Some("State")
        && args(f).str() == Some("AttackingAlone")
    {
        return Ok(Some(StaticCond::HostAttackingAlone));
    }
    // CR 303.4, 301.5: the host of the static's source.
    if kind(o) == Some("AttachedTo") && kind(args(o)) == Some("Source") {
        return Ok(Some(StaticCond::HostMatches(Box::new(filter(f)?))));
    }
    // CR 611.3a, 122.1: any other test of the static's own source.
    if source {
        return Ok(Some(StaticCond::SourceMatches(Box::new(filter(f)?))));
    }
    Ok(None)
}
