//! `gx-front::lower::found_read`: the card a search found, read
//! by a later instruction of the same body (CR 400.7, 608.2c, 701.23).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `TransitionWhere { Before, result: r, from: Library, to: Graveyard }` over the rest of a look | `ObjSet::Moved(i)`, `i` the look's effect index (`library::look_read::rest_mark`) | 608.2c, 401.4, 400.7j, 701.20a |
//! | `Matching { filter, Union { Transition { Before, result: r } } }` over the take of a look to the hand | `ObjSet::MovedWhere(i, filter)`, `i` the look's effect index: the cards it took that pass `filter` (`library::look_read::taken_mark`) | 608.2c, 400.7j, 701.20a |
//! | `One(Result { phase: After, result: r, index: 0 })` over a `Move` of `Selected` (a search's found card) to the battlefield, a hand or a graveyard | `ObjSet::Moved(i)`, `i` the move's effect index | 400.7, 608.2c |
//! | `ObjectMatches { object: Result { After, index 0 }, filter }` over such a `Move` after a `Search` | `Cond::Compare(Count(MovedWhere(i, filter)), Ge, 1)` | 400.7, 608.2c |
//!
//! The release names the move by its `result` id; the node is resolved like
//! a `Transition` of that move (the parent module marks it with the move's
//! effect index and its `set` hook reads the mark). What it names is the card
//! as the new object the move made (CR 400.7); the compiler reads nothing
//! when the search found no card or a replacement kept the card out of the
//! zone the move names (`gx-compile::routine::library`). A `Result` of any
//! other move is `m1_l19`'s (a target) and keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::lanes::m1_thisway::{EFFECT, Swap, with};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::filter::filter;
use crate::lower::library::look_read;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::filter::ObjSet;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The zones a found card is put into whose new object a later read finds.
const ZONES: &[&str] = &["Battlefield", "OwnersHand", "OwnersGraveyard"];

/// Whether `n` is `One(Result { After, index 0 })`, an `ObjectMatches` of a
/// `Result`, or the count of a look's rest: a node [`resolve`] may mark.
pub(in crate::lower) fn is_read(n: &Value) -> bool {
    (kind(n) == Some("One") && kind(args(n)) == Some("Result"))
        || (kind(n) == Some("ObjectMatches")
            && n.get(EFFECT).is_none()
            && args(n)
                .get("object")
                .is_some_and(|o| kind(o) == Some("Result")))
        || look_read::is_rest(n)
        || look_read::is_taken(n)
}

/// `n` as a marked `Transition` of the earlier `Move` of found cards in
/// `ins[..j]` that it names, with that move's effect index; `Ok(None)` for any
/// other node, left for its own hook.
pub(in crate::lower) fn resolve(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    if look_read::is_rest(n) {
        return look_read::rest_mark(ins, j, n);
    }
    if look_read::is_taken(n) {
        return look_read::taken_mark(ins, j, n);
    }
    if !is_read(n) {
        return Ok(None);
    }
    // "If it is a creature card": the test of the one card the move made.
    let test = kind(n) == Some("ObjectMatches");
    let a = if test {
        args(args(n).get("object").unwrap_or(&Value::Null))
    } else {
        args(args(n))
    };
    if a.get("phase").and_then(Value::str) != Some("After")
        || a.get("index").and_then(Value::int) != Some(0)
    {
        return Ok(None);
    }
    let Some(id) = a.get("result").and_then(Value::int) else {
        return Ok(None);
    };
    let Some(i) = ins[..j].iter().position(|x| {
        kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(id)
    }) else {
        return Ok(None);
    };
    let op = args(&ins[i]).get("operation").unwrap_or(&Value::Null);
    let m = args(op);
    let to = m.get("destination").unwrap_or(&Value::Null);
    if kind(op) != Some("Move")
        || kind(m.get("objects").unwrap_or(&Value::Null)) != Some("Selected")
        || !ZONES.iter().any(|z| to.get(z).is_some())
    {
        return Ok(None);
    }
    // Only a search's found card is a register the compiler keeps.
    let sel = args(m.get("objects").unwrap_or(&Value::Null)).int();
    if !ins[..i].iter().any(|x| {
        kind(x) == Some("Effect")
            && args(x).get("result").and_then(Value::int) == sel
            && kind(args(x).get("operation").unwrap_or(&Value::Null)) == Some("Search")
    }) {
        return Ok(None);
    }
    // The effect index of the move: how many effects the body lowers to
    // before it, the move being exactly one.
    let before = instructions(&ins[..i])?.len();
    if instructions(&ins[..=i])?.len() != before + 1 {
        return Ok(None);
    }
    let idx = i64::try_from(before).map_err(|_| shape("this way source"))?;
    if test {
        // CR 608.2c, 400.7: the condition reads the object the move made.
        return Ok(Some(with(n, EFFECT, Value::Int(idx))));
    }
    let t = Value::Obj(vec![
        (
            "args".into(),
            Value::Obj(vec![
                ("phase".into(), Value::Str("After".into())),
                ("result".into(), Value::Int(id)),
            ]),
        ),
        ("kind".into(), Value::Str("Transition".into())),
    ]);
    Ok(Some(with(&t, EFFECT, Value::Int(idx))))
}

/// CR 608.2c, 400.7: "if it is a creature card", the one card an earlier
/// move of a search's find made, a condition [`resolve`] marked with that
/// move's effect index: at least one of the moved set passes the filter.
pub(in crate::lower) fn cond(c: &Value) -> Option<Result<Cond, Refusal>> {
    let i = c
        .get(EFFECT)
        .and_then(Value::int)
        .filter(|_| kind(c) == Some("ObjectMatches"))?;
    Some((|| {
        let at = u8::try_from(i).map_err(|_| shape("this way source"))?;
        let moved = if super::lanes::m1_earlier::marked(c) {
            super::lanes::m1_earlier::moved(c)?
        } else {
            let f = filter(args(c).get("filter").unwrap_or(&Value::Null))?;
            ObjSet::MovedWhere(at, Box::new(f))
        };
        // Wrong lowering (scenario mutant): the move is taken as done.
        let least = i32::from(!crate::toggle::on("earlier-assumed-done"));
        Ok(Cond::Compare(
            Num::Count(Box::new(moved)),
            Cmp::Ge,
            Num::Fixed(least),
        ))
    })())
}
