//! `gx-front::lower::enter::price`: an optional life payment as a permanent enters, or else tapped
//! (CR 614.1c, 614.12a, 119.4).
//!
//! Design: [07-replacement.md](../../../../../docs/hld/07-replacement.md).

use super::{Refusal, args, body, kind, shape};
use crate::json::Value;
use gx_ir::enter::{Choose, Entry};

/// The entry of `ins` when it is an optional payment of life by the controller, then "if it was not
/// made, tapped"; `None` when the payment is of something else.
pub(super) fn life(ins: &[Value]) -> Option<Result<Entry, Refusal>> {
    let [pay, test] = ins else { return None };
    let p = args(pay)
        .get("operation")
        .filter(|o| kind(pay) == Some("Effect") && kind(o) == Some("PayCost"))?;
    let [part] = args(p).get("cost")?.get("parts")?.arr()? else {
        return None;
    };
    let n = part.get("Life")?;
    Some(read(args(p), n, test))
}

fn read(p: &Value, n: &Value, test: &Value) -> Result<Entry, Refusal> {
    let refuse = || shape("enter payment");
    let by_you = p
        .get("player")
        .is_some_and(|x| kind(x) == Some("AbilityController"));
    let optional = matches!(p.get("optional"), Some(Value::Bool(true)));
    let n = args(n)
        .int()
        .filter(|_| kind(n) == Some("Constant"))
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| n > 0);
    let a = args(test);
    let list = |k: &str| {
        a.get(k)
            .and_then(|b| b.get("instructions"))
            .and_then(Value::arr)
            .unwrap_or(&[])
    };
    let not_paid = a
        .get("condition")
        .is_some_and(|c| kind(c) == Some("Not") && kind(args(c)) == Some("PaymentChosen"));
    let mut then = Entry::default();
    if kind(test) == Some("If") {
        body(list("then"), &mut then)?;
    }
    let tapped = Entry {
        tapped: true,
        ..Entry::default()
    };
    match n {
        Some(n)
            if by_you && optional && not_paid && list("otherwise").is_empty() && then == tapped =>
        {
            Ok(Entry {
                choose: Some(Choose::PayLife(n)),
                ..Entry::default()
            })
        }
        _ => Err(refuse()),
    }
}
