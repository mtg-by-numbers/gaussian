//! `gx-front::lower::enter::day`: a permanent that makes it day (or night) as it
//! enters when it is neither yet (CR 732.1, 614.1c), an entry of its own.

use super::super::{Refusal, args, kind, shape};
use crate::json::Value;
use gx_ir::enter::Entry;
use gx_ir::flow::{Cond, DayNight};

/// "It becomes day (night)" among the instructions of an entry: the actor is
/// its controller. Whether it holds only when neither is [`conditional`]'s.
pub(super) fn action(a: &Value, e: &mut Entry) -> Result<(), Refusal> {
    let you = a
        .get("actor")
        .is_some_and(|c| kind(c) == Some("One") && kind(args(c)) == Some("AbilityController"));
    e.neither_becomes = match a.get("action").and_then(Value::str) {
        Some("BecomeDay") if you => Some(DayNight::Day),
        Some("BecomeNight") if you => Some(DayNight::Night),
        _ => return Err("Operation::Keyword".into()),
    };
    Ok(())
}

/// The entry for the `then` of an `If` that makes it `d`, under condition
/// `c`: only "neither day nor night" and nothing else in the `then`.
pub(super) fn conditional(then: &Entry, d: DayNight, c: Cond) -> Result<Entry, Refusal> {
    let only = !then.tapped && then.counters.is_empty() && then.copy.is_none();
    if only && c == Cond::DayNight(DayNight::Neither) {
        Ok(Entry {
            neither_becomes: Some(d),
            ..Entry::default()
        })
    } else {
        Err(shape("enter condition"))
    }
}
