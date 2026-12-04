//! `gx-front::lower::lanes::m1_s7`: the M1S-7 lane's lowering. A filter that
//! asks whether a candidate's controller was dealt combat damage by the
//! ability's source this turn (CR 120.2a, 510.2) lowers to
//! [`Filter::DealtDamageToControllerBySource`]. The release spells it
//! `ControlledBy(Matching { binding 0, condition })`, the condition an event
//! history count of the source's combat damage to that player, at least one,
//! this turn. Exactly that tree lowers; any other measure, window, grouping,
//! kind, source, recipient, binding or comparison refuses by shape, and
//! every other `ControlledBy` is the shared lowering's.

use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::filter::Filter;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "Expr::EventHistory",
    "HistoryMeasure::Occurrences",
    "HistoryWindow::ThisTurn",
    "PlayerSet::Matching",
];

/// This lane's hooks: an object filter's `ControlledBy` of a matching set.
pub const HOOKS: Hooks = Hooks {
    filter: Some(controlled_by),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether member `k` of `v` is the string `want`, else the refusal `why`.
fn is(v: &Value, k: &str, want: &str, why: &str) -> Result<(), String> {
    if at(v, k).str() == Some(want) {
        Ok(())
    } else {
        Err(shape(why))
    }
}

/// `v` is `kind` with the `One(Bound 0)` player set: the filter's own subject.
fn bound_zero(v: &Value, why: &str) -> Result<(), String> {
    let ok =
        kind(v) == Some("One") && kind(args(v)) == Some("Bound") && args(args(v)).int() == Some(0);
    ok.then_some(()).ok_or_else(|| shape(why))
}

/// The source's combat damage to the bound player: `Damage` of the grouping
/// `SourceRecipient`, kind `Combat`, from the permanent `Source` to `Bound 0`.
fn damage(ev: &Value) -> Result<(), String> {
    let d = ev.get("Damage").ok_or_else(|| shape("history event"))?;
    is(d, "grouping", "SourceRecipient", "history grouping")?;
    is(d, "kind", "Combat", "history event")?;
    is(d, "source_kind", "Permanent", "history source")?;
    is(d, "subject", "Recipient", "history event")?;
    let s = at(d, "sources");
    if kind(s) != Some("SameObject") || kind(args(s)) != Some("Source") {
        return Err(shape("history source"));
    }
    let r = at(d, "recipients");
    let one = r.get("Players").ok_or_else(|| shape("history recipient"))?;
    bound_zero(one, "history recipient")
}

/// "At least one": `Compare { comparison GreaterOrEqual, value Constant 1 }`.
fn at_least_one(t: &Value) -> Result<(), String> {
    let a = args(t);
    let one = kind(at(a, "value")) == Some("Constant") && args(at(a, "value")).int() == Some(1);
    if kind(t) == Some("Compare") && at(a, "comparison").str() == Some("GreaterOrEqual") && one {
        Ok(())
    } else {
        Err(shape("history compare"))
    }
}

/// `ControlledBy(Matching { binding 0, condition })` of the history count.
fn controlled_by(v: &Value) -> Answer<Filter> {
    if kind(v) != Some("ControlledBy") || kind(args(v)) != Some("Matching") {
        return None;
    }
    let m = args(args(v));
    let c = at(m, "condition");
    let h = at(args(c), "left");
    // Any other condition is no history count: the shared lowering's refusal.
    if kind(c) != Some("Compare") || kind(h) != Some("EventHistory") {
        return None;
    }
    Some(lower(m, c, args(h)).map(|()| Filter::DealtDamageToControllerBySource))
}

/// Checks the whole tree, naming the first part that is not the one shape.
fn lower(m: &Value, c: &Value, h: &Value) -> Result<(), String> {
    // CR 120.2a: the player asked about is the candidate's own controller.
    if at(m, "binding").int() != Some(0) {
        return Err(shape("history recipient"));
    }
    is(h, "measure", "Occurrences", "history measure")?;
    is(h, "window", "ThisTurn", "history window")?;
    damage(at(h, "event"))?;
    at_least_one(at(args(c), "test"))
}
