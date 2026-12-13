//! `gx-front::lower::lanes::m1_l25`: the M1L-25 and FILT-13 lane's lowering.
//! An object filter that counts counters, `Counters { kind, comparison,
//! value }` (CR 122.1), lowers to [`Filter::Counters`]:
//!
//! - `kind` is a counter the engine has an id for (`counter::kind`: a +1/+1 or
//!   -1/-1 counter, or a named kind), or `null`, a counter of any kind, which
//!   counts every counter on the object (CR 122.1; loyalty and defense
//!   counters are counters, CR 306.5b, 310.4b).
//! - `comparison` is `Equal`, `Less`, `LessOrEqual`, `Greater` or
//!   `GreaterOrEqual`; any other (an even/odd match) refuses by shape.
//! - `value` is any number the shared lowering reads; the compile step takes
//!   a constant from 0 to 127 and refuses the rest by name.
//!
//! Every other filter is the shared lowering's.

use super::super::filter::number;
use super::super::{args, counter, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::effect::Counter;
use gx_ir::filter::Filter;
use gx_ir::value::Cmp;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["ObjectFilter::Counters"];

/// This lane's hooks: an object filter's `Counters`.
pub const HOOKS: Hooks = Hooks {
    filter: Some(counters),
    triggered: Some(not_in_an_event),
    ..Hooks::NONE
};

/// The kind byte of a counters atom that counts every kind (`gx_prog::filter::atom::ANY_COUNTER`).
const ANY: u8 = 0xff;

/// The counter-pool id of a counter kind (CR 122.1), as the compiler's
/// `routine::counter::of` names it; `gx-compile` tests the two agree.
pub const fn counter_id(c: Counter) -> u8 {
    match c {
        Counter::PlusOne => 1,
        Counter::MinusOne => 2,
        Counter::Loyalty => 3,
        Counter::Defense => 4,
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
        // `counter::kind` makes only a `Plain` that has an id.
        Counter::Plain(i) => match gx_ir::effect::plain_counter_id(i) {
            Some(id) => id,
            None => ANY,
        },
        // `counters` refuses a keyword or player counter before it asks for an id.
        Counter::Keyword(_) | Counter::Poison | Counter::Energy => ANY,
    }
}

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The comparison of a counter count (CR 122.1); an even/odd match is a
/// shape no atom holds.
fn comparison(name: Option<&str>) -> Result<Cmp, String> {
    Ok(match name {
        Some("Equal") => Cmp::Eq,
        Some("Less") => Cmp::Lt,
        Some("LessOrEqual") => Cmp::Le,
        Some("Greater") => Cmp::Gt,
        Some("GreaterOrEqual") => Cmp::Ge,
        _ => return Err(shape("counter comparison")),
    })
}

/// `Counters { kind, comparison, value }`.
fn counters(v: &Value) -> Answer<Filter> {
    if kind(v) != Some("Counters") {
        return None;
    }
    let a = args(v);
    // A node with no comparison is no counters filter the parser makes: the
    // shared lowering refuses it by its kind.
    at(a, "comparison").str()?;
    Some((|| {
        let k = at(a, "kind");
        let id = match k {
            Value::Null => ANY,
            // CR 122.1b: no counters atom names a keyword or player counter's id yet.
            _ => match counter::kind(k)? {
                Counter::Keyword(_) | Counter::Poison | Counter::Energy => {
                    return Err(shape("keyword counter filter"));
                }
                c => counter_id(c),
            },
        };
        Ok(Filter::Counters {
            kind: id,
            cmp: comparison(at(a, "comparison").str())?,
            value: number(at(a, "value"))?,
        })
    })())
}

/// Whether `v` holds a counters filter anywhere.
fn holds_counters(v: &Value) -> bool {
    let own =
        kind(v) == Some("Counters") && v.get("args").is_some_and(|a| a.get("comparison").is_some());
    own || v.arr().is_some_and(|a| a.iter().any(holds_counters))
        || v.obj()
            .is_some_and(|o| o.iter().any(|(_, x)| holds_counters(x)))
}

/// A triggered ability whose event spec counts counters (CR 603.2, 122.1,
/// 603.10a: "whenever a creature you control with a +1/+1 counter dies"):
/// the event's subject has left, and last-known information keeps no count
/// (CR 122.2), so no trigger site reads one. The card stays unlowered under a
/// named shape refusal rather than lowering and failing to compile.
fn not_in_an_event(_args: &Value, event: &Value) -> Answer<Ability> {
    // CR 603.8: a state trigger reads the source as it is, not a departed
    // subject (`m1_state`).
    (holds_counters(event) && !super::m1_state::is_state(event))
        .then(|| Err(shape("counter filter in a trigger event")))
}
