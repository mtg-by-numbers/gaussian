//! `gx-front::lower::lanes::m1_l25`: the M1L-25 lane's lowering. An object
//! filter that counts counters of a named kind, `Counters { kind: Named,
//! comparison, value }` (CR 122.1), lowers to [`Filter::Counters`] under
//! `Equal`, `LessOrEqual` and `GreaterOrEqual`, the kind through
//! `counter::kind` and the value through the shared number lowering. Every
//! other shape (a +1/+1 or -1/-1 pair, no kind, a strict comparison) is the
//! shared lowering's refusal, `ObjectFilter::Counters`: FILT-13 lowers them.

use super::super::filter::number;
use super::super::{args, counter, kind};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::effect::Counter;
use gx_ir::filter::Filter;
use gx_ir::value::Cmp;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["ObjectFilter::Counters"];

/// This lane's hooks: an object filter's `Counters`.
pub const HOOKS: Hooks = Hooks {
    filter: Some(counters),
    ..Hooks::NONE
};

/// The counter-pool id of a counter kind (CR 122.1), as the compiler's
/// `routine::counter::of` names it; `gx-compile` tests the two agree.
pub const fn counter_id(c: Counter) -> u8 {
    match c {
        Counter::PlusOne => 1,
        Counter::MinusOne => 2,
        Counter::Loyalty => 3,
        Counter::Stun => 5,
        Counter::Page => 6,
        Counter::Lore => 10,
        Counter::Level => 11,
        Counter::Charge => 12,
        Counter::Gold => 13,
        Counter::Soul => 14,
        Counter::Incubation => 15,
        Counter::Fellowship => 16,
        Counter::Divinity => 17,
        Counter::Revival => 18,
        Counter::Wish => 19,
        Counter::Bait => 20,
        Counter::Stash => 21,
    }
}

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The comparison of a counter count (CR 122.1) this lane lowers.
fn comparison(name: Option<&str>) -> Option<Cmp> {
    Some(match name {
        Some("Equal") => Cmp::Eq,
        Some("LessOrEqual") => Cmp::Le,
        Some("GreaterOrEqual") => Cmp::Ge,
        _ => return None,
    })
}

/// `Counters { kind: Named, comparison, value }`.
fn counters(v: &Value) -> Answer<Filter> {
    if kind(v) != Some("Counters") {
        return None;
    }
    let a = args(v);
    let k = at(a, "kind");
    let cmp = comparison(at(a, "comparison").str())?;
    k.get("Named")?;
    Some((|| {
        Ok(Filter::Counters {
            kind: counter_id(counter::kind(k)?),
            cmp,
            value: number(at(a, "value"))?,
        })
    })())
}
