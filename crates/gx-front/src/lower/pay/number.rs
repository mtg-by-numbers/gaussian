//! `gx-front::lower::pay::number`: which payment of its body a condition asks
//! about (CR 118.12, 608.2c).
//!
//! The release names a payment by the result id its instruction has among all
//! the instructions of the ability (`PaymentChosen(r)` of the `PayCost` whose
//! `result` is `r`); [`gx_ir::flow::Cond::Paid`] counts payments alone, in the
//! order the compiler writes them: an `If`'s `otherwise` before its `then`, and
//! a body of its own (a delayed or reflexive trigger) from zero. "Counter it
//! unless its controller pays {X}, where X is ..." binds a value first, so its
//! one payment has id 1 and number 0.

use crate::json::Value;
use crate::lower::{args, kind};
use std::cell::RefCell;

std::thread_local! {
    /// The ability being lowered: each payment's result id and its number.
    static OF: RefCell<Vec<(i64, u8)>> = const { RefCell::new(Vec::new()) };
}

/// Restores the enclosing ability's payments when a nested one is lowered.
pub(in crate::lower) struct Scope(Vec<(i64, u8)>);

impl Drop for Scope {
    fn drop(&mut self) {
        OF.with(|c| c.replace(core::mem::take(&mut self.0)));
    }
}

/// Numbers the payments of ability `a` until the scope ends.
pub(in crate::lower) fn enter(a: &Value) -> Scope {
    let mut out = Vec::new();
    walk(a, &mut 0, &mut out);
    Scope(OF.with(|c| c.replace(out)))
}

/// Numbers the payments of the spell `paid`, what a spell does when its optional cost was paid, until the scope
/// ends: past those of `unpaid`, for the two are the arms of one `If` (CR 702.33d, 608.2c).
pub(in crate::lower) fn enter_paid(unpaid: &Value, paid: &Value) -> Scope {
    let (mut next, mut out) = (0, Vec::new());
    for v in [unpaid, paid] {
        out.clear();
        let body = args(v).get("body");
        body.into_iter().for_each(|b| walk(b, &mut next, &mut out));
    }
    Scope(OF.with(|c| c.replace(out)))
}

fn walk(v: &Value, next: &mut u8, out: &mut Vec<(i64, u8)>) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| walk(x, next, out)),
        Value::Obj(m) => {
            if kind(v) == Some("If") {
                let a = args(v);
                for arm in ["otherwise", "then"] {
                    a.get(arm).into_iter().for_each(|x| walk(x, next, out));
                }
                return;
            }
            // "Pay any amount of {E}" is a payment too (CR 107.14, 118.12).
            let pays = |op: &Value| kind(op).is_some_and(|k| super::takes(k, args(op)));
            if kind(v) == Some("Effect")
                && args(v).get("operation").is_some_and(pays)
                && let Some(r) = args(v).get("result").and_then(Value::int)
            {
                out.push((r, *next));
                *next = next.saturating_add(1);
            }
            for (k, x) in m {
                if k == "body" && own_body(v) {
                    walk(x, &mut 0, out);
                } else {
                    walk(x, next, out);
                }
            }
        }
        _ => {}
    }
}

/// Whether `v` is the arguments of an ability, whose body is one routine; an
/// `Optional`'s, a loop's or a mode's (CR 700.2a) body is part of the one it
/// stands in.
fn own_body(v: &Value) -> bool {
    v.get("weight").is_none() && ["announcement", "event"].iter().any(|k| v.get(k).is_some())
}

/// The number of the payment whose result id is `r`: `r` itself when no
/// payment of the ability has it, `None` when two bodies' payments share the
/// id and not the number.
pub(super) fn of(r: i64) -> Option<u8> {
    OF.with(|c| {
        let c = c.borrow();
        let mut at = c.iter().filter(|p| p.0 == r).map(|p| p.1);
        match at.next() {
            None => u8::try_from(r).ok(),
            Some(n) => at.all(|m| m == n).then_some(n),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn pay(r: u8) -> String {
        format!(
            r#"{{"kind":"Effect","args":{{"operation":{{"kind":"PayCost","args":{{}}}},"result":{r}}}}}"#
        )
    }

    /// CR 118.12, 608.2c: payments are counted alone, an `If`'s `otherwise` first,
    /// and a delayed trigger's body from zero.
    #[test]
    fn payments_are_counted_in_the_order_they_are_written() {
        let nested = format!(
            r#"{{"kind":"CreateDelayedTrigger","args":{{"body":{{"instructions":[{}]}},"event":null}}}}"#,
            pay(7)
        );
        let branch = format!(
            r#"{{"kind":"If","args":{{"condition":null,"otherwise":{{"instructions":[{}]}},"then":{{"instructions":[{}]}}}}}}"#,
            pay(4),
            pay(5)
        );
        let a = format!(
            r#"{{"kind":"Triggered","args":{{"body":{{"instructions":[{},{nested},{branch}]}}}}}}"#,
            pay(1)
        );
        let _s = enter(&parse(a.as_bytes()).expect("sample JSON parses"));
        assert_eq!(
            [1, 5, 4, 7, 9].map(of),
            [Some(0), Some(2), Some(1), Some(0), Some(9)]
        );
        let any = r#"{"kind":"Effect","args":{"operation":{"kind":"PayAnyAmount","args":{
            "actor":{"kind":"One","args":{"kind":"AbilityController"}},"resource":"Energy"}},
            "result":1}}"#;
        let a = format!(
            r#"{{"kind":"Spell","args":{{"body":{{"instructions":[{any},{}]}}}}}}"#,
            pay(2)
        );
        let _s = enter(&parse(a.as_bytes()).expect("sample JSON parses"));
        assert_eq!([1, 2].map(of), [Some(0), Some(1)]);
        let twice = format!(r#"[{},{},{nested}]"#, pay(1), pay(7));
        let _t = enter(&parse(twice.as_bytes()).expect("sample JSON parses"));
        assert_eq!(of(7), None);
    }
}
