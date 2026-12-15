//! `gx-front::lower::lanes::paid_cast`: a spell body that tests the object its
//! additional cost paid against a filter (CR 400.7j, 608.2h).
//!
//! `Compare(CountObjects(Matching(f, CostObjects(Casting{ability:0}, [0],
//! Before, Performed))), > 0 | >= 1)` lowers to `Cond::Is(ObjRef::Paid(0), f)`.
//! `CostObjectView::Performed` is exempted strictly inside a `Spell` ability
//! whose every occurrence is this matched shape ([`exempt`]).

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

/// Whether `v` is `"Activation"` or `{"Casting": {"ability": 0}}` (CR 400.7j).
pub(in crate::lower) fn is_payment(v: &Value) -> bool {
    v.str() == Some("Activation")
        || field(v, "Casting").get("ability").and_then(Value::int) == Some(0)
}

fn matched_filter<'a>(left: &'a Value, test: &Value) -> Option<&'a Value> {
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
    let ok = part.int() == Some(0)
        && field(field(oa, "payment"), "Casting")
            .get("ability")
            .and_then(Value::int)
            == Some(0)
        && field(oa, "phase").str() == Some("Before")
        && field(oa, "view").str() == Some("Performed");
    ok.then(|| field(args(m), "filter"))
}

/// Lowers the matched `Compare` to `Cond::Is(ObjRef::Paid(0), f)` (`flow::compare_cond`).
pub(in crate::lower) fn cond(left: &Value, test: &Value) -> Option<Result<Cond, Refusal>> {
    let f = matched_filter(left, test)?;
    Some(super::super::filter::filter(f).map(|f| Cond::Is(ObjRef::Paid(0), f)))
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
    if k != "CostObjectView::Performed" || kind(a) != Some("Spell") {
        return false;
    }
    let mut n = [0; 2];
    tally(a, &mut n);
    n[0] > 0 && n[0] == n[1]
}
