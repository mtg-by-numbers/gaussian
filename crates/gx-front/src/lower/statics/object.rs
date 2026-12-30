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
use gx_ir::filter::Filter;
use gx_ir::statics::StaticCond;
use gx_ir::value::Cmp;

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
    // CR 506.5: attacking alone.
    if source && kind(f) == Some("State") && args(f).str() == Some("AttackingAlone") {
        return Ok(Some(StaticCond::SourceAttackingAlone));
    }
    // CR 506.5, 303.4: the host of the static's source attacking alone.
    if kind(o) == Some("AttachedTo")
        && kind(args(o)) == Some("Source")
        && kind(f) == Some("State")
        && args(f).str() == Some("AttackingAlone")
    {
        return Ok(Some(StaticCond::HostAttackingAlone));
    }
    // CR 303.4, 301.5: the host of the static's source.
    if kind(o) == Some("AttachedTo") && kind(args(o)) == Some("Source") {
        let f = own_sizes(f, o).map_or_else(|| filter(f), Ok)?;
        return Ok(Some(StaticCond::HostMatches(Box::new(f))));
    }
    // CR 611.3a, 122.1: any other test of the static's own source.
    if source {
        return Ok(Some(StaticCond::SourceMatches(Box::new(filter(f)?))));
    }
    // CR 401.5, 611.3a: the top card of your library matches a filter.
    if is_your_library_top(o) {
        return Ok(Some(StaticCond::LibraryTopMatches(Box::new(filter(f)?))));
    }
    Ok(None)
}

/// Whether `o` is `Query { index: 0, objects: Zone { Library, AbilityController, Any } }`.
fn is_your_library_top(o: &Value) -> bool {
    let a = args(o);
    if kind(o) != Some("Query") || a.get("index").and_then(Value::int) != Some(0) {
        return false;
    }
    let Some(objs) = a.get("objects").filter(|v| kind(v) == Some("Zone")) else {
        return false;
    };
    let za = args(objs);
    let Some(scope) = za.get("scope").and_then(|s| s.get("Players")) else {
        return false;
    };
    za.get("filter").and_then(kind) == Some("Any")
        && scope.get("zone").and_then(Value::str) == Some("Library")
        && scope
            .get("players")
            .is_some_and(|p| kind(p) == Some("One") && kind(args(p)) == Some("AbilityController"))
}

/// "Its toughness is greater than its power" (CR 208.1): the filter `f` of the object `o` that compares one of
/// the two sizes of `o` with the other.
fn own_sizes(f: &Value, o: &Value) -> Option<Filter> {
    let (a, size) = (args(f), |v: &Value| {
        v.get("property").and_then(Value::str).map(str::to_owned)
    });
    let test = a.get("test").filter(|_| kind(f) == Some("Property"))?;
    let than = args(test)
        .get("value")
        .filter(|_| kind(test) == Some("Compare"))?;
    let of = args(than);
    let same = kind(than) == Some("ObjectProperty")
        && of.get("object") == Some(o)
        && of.get("information").and_then(Value::str) == Some("CurrentOrLastKnown");
    let toughness_first = match (size(a)?.as_str(), size(of)?.as_str()) {
        ("Toughness", "Power") => true,
        ("Power", "Toughness") => false,
        _ => return None,
    };
    // The filter asks of the power against the toughness.
    let cmp = match args(test).get("comparison").and_then(Value::str)? {
        "Greater" if toughness_first => Cmp::Lt,
        "Greater" => Cmp::Gt,
        "Equal" => Cmp::Eq,
        _ => return None,
    };
    same.then_some(Filter::PowerVsToughness(cmp))
}
