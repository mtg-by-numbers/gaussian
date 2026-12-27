//! `gx-front::lower::lanes::paid_cast`: a spell or an activated ability that
//! tests the object its cost paid against a filter (CR 400.7j, 608.2h).
//!
//! `Compare(CountObjects(Matching(f, CostObjects(p, [k], phase, Performed))),
//! > 0 | >= 1)` lowers to `Cond::Is(ObjRef::Paid(k), f)`:
//!
//! | The payment `p` | `k` | `phase` |
//! |---|---|---|
//! | a spell's additional cost, `Casting { ability: 0 }` | 0 | `Before` |
//! | `Activation` | the cost part | `Before`; `After` for a discarded card, whose characteristics the discard leaves as they were (CR 701.9) |
//!
//! `CostObjectView::Performed` is exempted strictly inside a `Spell` or
//! `Activated` ability whose every occurrence is this matched shape ([`exempt`]).

use super::m1_t4::raw;
use super::Hooks;
use crate::json::Value;
use crate::lower::{Refusal, args, kind};
use gx_ir::filter::ObjRef;
use gx_ir::flow::Cond;

/// Globally lowered kinds: none; `CostObjectView::Performed` is [`exempt`]ed per ability.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the scoped census exemption.
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

use std::cell::Cell;

thread_local! {
    /// The sole `Casting::AdditionalCost` ability index of the face being
    /// lowered (when the face has one), so `PaymentRef::Casting { ability: k }`
    /// resolves even when another ability (e.g. a keyword mechanic) precedes it.
    static ADDITIONAL_AT: Cell<Option<i64>> = const { Cell::new(None) };
}

fn is_additional_cost(a: &Value) -> bool {
    let Some(k) = raw(a, "kind").and_then(Value::str) else {
        return false;
    };
    if k == "WithPresentation" {
        return raw(a, "args")
            .and_then(|x| raw(x, "ability"))
            .is_some_and(is_additional_cost);
    }
    k == "Casting"
        && raw(a, "args")
            .and_then(|x| raw(x, "AdditionalCost"))
            .is_some()
}

/// Runs `f` with the face's sole `AdditionalCost` ability index recorded.
pub(in crate::lower) fn with_additional<T>(abs: &[Value], f: impl FnOnce() -> T) -> T {
    let mut hits = abs
        .iter()
        .enumerate()
        .filter(|(_, a)| is_additional_cost(a))
        .map(|(i, _)| i as i64);
    let sole = match (hits.next(), hits.next()) {
        (Some(i), None) => Some(i),
        _ => None,
    };
    let prev = ADDITIONAL_AT.with(|c| c.replace(sole));
    let out = f();
    ADDITIONAL_AT.with(|c| c.set(prev));
    out
}

/// Whether `v` is `"Activation"` or `{"Casting": {"ability": k}}` pointing at
/// the face's sole `AdditionalCost` ability (or `0` in standalone tests; CR 400.7j).
pub(in crate::lower) fn is_payment(v: &Value) -> bool {
    if v.str() == Some("Activation") {
        return true;
    }
    let Some(ab) = field(v, "Casting").get("ability").and_then(Value::int) else {
        return false;
    };
    ab == ADDITIONAL_AT.with(Cell::get).unwrap_or(0)
}

/// The cost part `k` and the filter of a matched test.
fn matched_filter<'a>(left: &'a Value, test: &Value) -> Option<(u8, &'a Value)> {
    if kind(test) != Some("Compare") || kind(left) != Some("CountObjects") {
        return None;
    }
    let ta = args(test);
    let val = field(ta, "value");
    let pos = matches!(
        (field(ta, "comparison").str(), kind(val), args(val).int()),
        (Some("Greater"), Some("Constant"), Some(0))
            | (Some("GreaterOrEqual"), Some("Constant"), Some(1))
    );
    let m = args(left);
    let objs = field(args(m), "objects");
    if !pos || kind(m) != Some("Matching") || kind(objs) != Some("CostObjects") {
        return None;
    }
    let oa = args(objs);
    let [part] = field(oa, "component").arr()? else {
        return None;
    };
    let part = u8::try_from(part.int()?).ok().filter(|k| *k < 8)?;
    let phase = field(oa, "phase").str();
    let ok = field(oa, "view").str() == Some("Performed")
        && if field(oa, "payment").str() == Some("Activation") {
            matches!(phase, Some("Before" | "After"))
        } else {
            part == 0 && is_payment(field(oa, "payment")) && phase == Some("Before")
        };
    ok.then(|| (part, field(args(m), "filter")))
}

/// Lowers the matched `Compare` to `Cond::Is(ObjRef::Paid(k), f)` (`flow::compare_cond`).
pub(in crate::lower) fn cond(left: &Value, test: &Value) -> Option<Result<Cond, Refusal>> {
    let (k, f) = matched_filter(left, test)?;
    Some(super::super::filter::filter(f).map(|f| Cond::Is(ObjRef::Paid(k), f)))
}

fn tally(v: &Value, n: &mut [u32; 2]) {
    if let Some(items) = v.arr() {
        items.iter().for_each(|x| tally(x, n));
    }
    let Some(members) = v.obj() else { return };
    if kind(v) == Some("CostObjects") && field(args(v), "view").str() == Some("Performed") {
        n[0] += 1;
    }
    if kind(v) == Some("Compare") {
        let a = args(v);
        n[1] += u32::from(matched_filter(field(a, "left"), field(a, "test")).is_some());
    }
    members.iter().for_each(|(_, x)| tally(x, n));
}

fn exempt(a: &Value, k: &str) -> bool {
    // A note on how the text is shown changes no ability.
    if kind(a) == Some("WithPresentation") {
        return exempt(field(args(a), "ability"), k);
    }
    if k != "CostObjectView::Performed" || !matches!(kind(a), Some("Spell" | "Activated")) {
        return false;
    }
    let mut n = [0; 2];
    tally(a, &mut n);
    n[0] > 0 && n[0] == n[1]
}
