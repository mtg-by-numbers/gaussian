//! `gx-front::lower::players::dealt`: a filter that
//! asks whether a candidate's controller was dealt combat damage by the
//! ability's source this turn (CR 120.2a, 510.2) lowers to
//! [`Filter::DealtDamageToControllerBySource`]. The release spells it
//! `ControlledBy(Matching { binding 0, condition })`, the condition an event
//! history count of the source's combat damage to that player, at least one,
//! this turn. Exactly that tree lowers; any other measure, window, grouping,
//! kind, source, recipient, binding or comparison refuses by shape, and
//! every other `ControlledBy` is `filter::filter`'s.

use crate::json::Value;
use crate::lower::dmgtrig::by_hit;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::filter::Filter;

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

/// The source's damage to the bound player: `Damage` of the grouping `SourceRecipient` from the
/// permanent `Source` to `Bound 0`, and whether only combat damage counts (CR 510.2).
fn damage(ev: &Value) -> Result<bool, String> {
    let d = ev.get("Damage").ok_or_else(|| shape("history event"))?;
    if !by_hit(d, false) {
        return Err(shape("history grouping"));
    }
    let combat = match at(d, "kind").str() {
        Some("Combat") => true,
        Some("Any") => false,
        _ => return Err(shape("history event")),
    };
    is(d, "source_kind", "Permanent", "history source")?;
    is(d, "subject", "Recipient", "history event")?;
    let s = at(d, "sources");
    if kind(s) != Some("SameObject") || kind(args(s)) != Some("Source") {
        return Err(shape("history source"));
    }
    let r = at(d, "recipients");
    let one = r.get("Players").ok_or_else(|| shape("history recipient"))?;
    bound_zero(one, "history recipient").map(|()| combat)
}

/// Whether the history `h` with the test `t` is "was dealt damage by the source this turn" of the
/// bound player 0 (CR 120.3a), and whether only combat damage counts.
pub(super) fn by_source(h: &Value, t: &Value) -> Result<bool, String> {
    is(h, "measure", "Occurrences", "history measure")?;
    is(h, "window", "ThisTurn", "history window")?;
    at_least_one(t)?;
    damage(at(h, "event"))
}

/// "At least one": `Compare { comparison GreaterOrEqual, value Constant 1 }`.
pub(in crate::lower) fn at_least_one(t: &Value) -> Result<(), String> {
    let a = args(t);
    let one = kind(at(a, "value")) == Some("Constant") && args(at(a, "value")).int() == Some(1);
    if kind(t) == Some("Compare") && at(a, "comparison").str() == Some("GreaterOrEqual") && one {
        Ok(())
    } else {
        Err(shape("history compare"))
    }
}

/// The filter `ControlledBy` the players `p` when `p` is the `Matching` of the history count.
pub(in crate::lower) fn controlled_by(p: &Value) -> Option<Result<Filter, Refusal>> {
    if kind(p) != Some("Matching") {
        return None;
    }
    let m = args(p);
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
    // The atom reads combat damage alone (CR 510.2).
    if !damage(at(h, "event"))? {
        return Err(shape("history event"));
    }
    at_least_one(at(args(c), "test"))
}
