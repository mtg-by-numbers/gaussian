//! `gx-front::lower::result_set::kept`: what an instruction moved, kept under an id of its own for
//! the reads no effect index serves (CR 608.2c, 608.2d).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | a mover of result `r` ([`super::MOVERS`]), alone or in an arm of an `If` or an `Optional`, whose moved set a later instruction of the same list reads | `Effect::Kept(KEPT + r, mover)`; the read is `ObjSet::Moved(KEPT + r)` or `MovedWhere(KEPT + r, ..)` | 608.2c |
//! | `Result { After, r }` of such a mover, as `One` of it, in `ObjectMatches` or in `ObjectProperty` | the kept set, a count of its members that pass, the sum over it | 608.2c, 608.2h |
//! | `Search` of result `r`, its cards revealed and then offered to a player by `ChooseObjects { objects: Selected(r) }` | the same, the offered set `Moved(KEPT + r)` | 701.23a, 701.20a, 608.2d |
//!
//! Asked last, for the reads that `m1_thisway` could not name by the index of an effect; the
//! reads of a `Result` once the body refused `shape:result after` ([`results`]). The
//! tests of which read names which objects are [`super`]'s. A mover in a loop over
//! players keeps one set, what all its passes moved; a trigger's own body reads its own results.

use super::{
    ARMS, FAM, Read, acted_on, cards_only, fits, leaves, moved_one_choice, parse, result, sent_to,
    whole,
};
use crate::json::Value;
use crate::lower::ability::instructions_at;
use crate::lower::lanes::entered_ref::ENTERED;
use crate::lower::lanes::m1_thisway::{EFFECT, with};
use crate::lower::lanes::pick_set::{KEPT_SET, any_of, kept_where, node, total};
use crate::lower::lanes::shown_set::one_found;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::{Effect, KEPT};

/// The member of a mover's `Effect` node that holds the id its objects are kept under.
const KEEP: &str = "keep";
/// The result ids a kept set may have (`pick_set`'s own ids are above them).
const IDS: std::ops::Range<i64> = 0..48;

/// Lowers `ins[at]` and all after it when a later instruction reads what a mover in `ins[at]`
/// moved and no other reader took the read.
pub(in crate::lower) fn run(
    ins: &[Value],
    at: usize,
    base: usize,
) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    let mut found = Vec::new();
    movers(ins.get(at)?, &mut found);
    let mut list = ins[at..].to_vec();
    let mut changed = false;
    for (r, op) in found {
        let hits: Vec<_> = if kind(op) == Some("Search") {
            offered(&list[1..], r)
        } else {
            list[1..].iter().map(|x| mark(x, r, op)).collect()
        };
        if hits.iter().all(Option::is_none) {
            continue;
        }
        changed = true;
        list[0] = keep(&list[0], r);
        for (x, new) in list[1..].iter_mut().zip(hits) {
            if let Some(new) = new {
                *x = new;
            }
        }
    }
    changed.then(|| {
        let since = crate::fields::mark();
        let out = instructions_at(&list, base);
        if out.is_ok() {
            for (old, new) in ins[at..].iter().zip(&list) {
                crate::fields::read_rewritten(since, old, new);
            }
        }
        (ins.len() - at, out)
    })
}

/// The choices of `rest` among the cards that the search `r` found, each reading the kept set, once
/// the cards were revealed: a player picks only among cards they see (CR 701.20a, 608.2d).
fn offered(rest: &[Value], r: i64) -> Vec<Option<Value>> {
    let mut shown = false;
    let mut out = Vec::with_capacity(rest.len());
    for x in rest {
        let op = args(x)
            .get("operation")
            .filter(|_| kind(x) == Some("Effect"));
        let of = op.and_then(|op| {
            let of = args(op).get("objects")?;
            let mine = kind(of) == Some("Selected") && args(of).int() == Some(r);
            mine.then_some((kind(op), of))
        });
        shown |= matches!(of, Some((Some("Reveal"), _)));
        out.push(match of {
            // Your own choice among the cards you found is `Library::SplitFound`'s.
            Some((Some("ChooseObjects"), of)) if shown && !yours(x) => {
                crate::fields::read(of);
                let id = Value::Int(i64::from(KEPT) + r);
                Some(replace(x, of, &node(KEPT_SET, id)))
            }
            _ => None,
        });
    }
    out
}

/// Whether the ability's controller makes the choice `x`.
fn yours(x: &Value) -> bool {
    let who = args(x)
        .get("operation")
        .and_then(|op| args(op).get("player"));
    who.and_then(kind) == Some("AbilityController")
}

/// The one effect of a mover whose arguments `a` carry an id, kept under it.
pub(in crate::lower) fn wrap(a: &Value, list: Vec<Effect>) -> Result<Vec<Effect>, Refusal> {
    let Some(id) = a.get(KEEP).and_then(Value::int) else {
        return Ok(list);
    };
    let id = u8::try_from(id).map_err(|_| shape("kept move"))?;
    let Ok([one]) = <[Effect; 1]>::try_from(list) else {
        return Err(shape("kept move"));
    };
    Ok(vec![Effect::Kept(id, Box::new(one))])
}

/// The result and the operation of each mover in `x`, or in the arms in it.
fn movers<'a>(x: &'a Value, out: &mut Vec<(i64, &'a Value)>) {
    let a = args(x);
    match kind(x) {
        Some("Effect") => {
            let r = a.get("result").and_then(Value::int);
            if let (Some(r), Some(op)) = (r.filter(|r| IDS.contains(r)), a.get("operation"))
                && (leaves(op) || kind(op) == Some("Search"))
            {
                out.push((r, op));
            }
        }
        // A loop's moves go into one set that is emptied before the first pass (CR 608.2c).
        Some("If" | "Optional" | "ForEachPlayer") => {
            for arm in ARMS {
                let list = a.get(arm).and_then(|b| b.get("instructions"));
                for i in list.and_then(Value::arr).unwrap_or(&[]) {
                    movers(i, out);
                }
            }
        }
        _ => {}
    }
}

/// `x` with the id on the mover of result `r`.
fn keep(x: &Value, r: i64) -> Value {
    let a = args(x);
    if kind(x) == Some("Effect") {
        if a.get("result").and_then(Value::int) != Some(r) {
            return x.clone();
        }
        return with(x, "args", with(a, KEEP, Value::Int(i64::from(KEPT) + r)));
    }
    if !matches!(kind(x), Some("If" | "Optional" | "ForEachPlayer")) {
        return x.clone();
    }
    let mut a = a.clone();
    for arm in ARMS {
        let list = a.get(arm).and_then(|b| b.get("instructions"));
        let Some(list) = list.and_then(Value::arr) else {
            continue;
        };
        let list = list.iter().map(|i| keep(i, r)).collect();
        let body = with(
            a.get(arm).unwrap_or(&Value::Null),
            "instructions",
            Value::Arr(list),
        );
        a = with(&a, arm, body);
    }
    with(x, "args", a)
}

/// Lowers the instructions of a body in which some `Result { After }` has no reader of its own
/// (`shape:result after`): each such read of a mover before it names the mover's kept set.
pub(in crate::lower) fn results(ins: &[Value]) -> Result<Vec<Effect>, Refusal> {
    let list = marked_list(ins).ok_or_else(|| shape("result after"))?;
    let since = crate::fields::mark();
    let out = instructions_at(&list, 0)?;
    for (old, new) in ins.iter().zip(&list) {
        crate::fields::read_rewritten(since, old, new);
    }
    Ok(out)
}

/// The copy of the list `ins`, and of the lists in its arms, with each mover whose one object is
/// read by `Result` kept and the reads marked.
fn marked_list(ins: &[Value]) -> Option<Vec<Value>> {
    let mut list = ins.to_vec();
    let mut changed = false;
    for at in 0..list.len() {
        let at_first = list.get(at)?.clone();
        let mut found = Vec::new();
        movers(&at_first, &mut found);
        found.retain(|(_, op)| moves_one(&list, at, op));
        for (r, op) in found {
            let hits: Vec<_> = (list.iter().skip(at + 1))
                .map(|x| map(x, &|n| one(n, r, op).inspect(|_| crate::fields::read(n))))
                .collect();
            let mut read = list
                .iter()
                .skip(at + 1)
                .zip(&hits)
                .filter(|(_, new)| new.is_some());
            // CR 608.2d: a move not made leaves nothing to test, which is no "otherwise".
            let declined =
                kind(&at_first) != Some("Effect") && read.clone().any(|(x, _)| two_ways(x));
            if read.next().is_none() || declined {
                continue;
            }
            changed = true;
            if let Some(x) = list.get_mut(at) {
                *x = keep(x, r);
            }
            for (x, new) in list.iter_mut().skip(at + 1).zip(hits) {
                if let Some(new) = new {
                    *x = new;
                }
            }
        }
        if let Some(new) = map(list.get(at)?, &|n| {
            let inner = n.get("instructions").and_then(Value::arr)?;
            Some(with(n, "instructions", Value::Arr(marked_list(inner)?)))
        }) {
            (changed, list[at]) = (true, new);
        }
    }
    changed.then_some(list)
}

/// Whether the move `op` in `list[at]` moves one object at most, the one a later "it" names: one
/// object, one chosen, or the one card a reveal found (CR 608.2c).
fn moves_one(list: &[Value], at: usize, op: &Value) -> bool {
    let objects = args(op).get("objects").filter(|_| kind(op) == Some("Move"));
    objects.is_some_and(|o| {
        kind(o) == Some("One") || moved_one_choice(list, at, op) || one_found(&list[..at], o)
    })
}

/// Whether `x` is an `If` that does something when its condition is false.
fn two_ways(x: &Value) -> bool {
    let other = args(x).get("otherwise").and_then(|b| b.get("instructions"));
    kind(x) == Some("If") && other.and_then(Value::arr).is_some_and(|l| !l.is_empty())
}

/// `v` with each read of what `op`, the mover of result `r`, moved marked by the id.
fn mark(v: &Value, r: i64, op: &Value) -> Option<Value> {
    map(v, &|n| read(n, r, op).inspect(|_| crate::fields::read(n)))
}

/// The copy of `v` with each outermost node that `new` answers for changed; `None` for no change.
fn map(v: &Value, new: &dyn Fn(&Value) -> Option<Value>) -> Option<Value> {
    // A trigger it creates resolves on its own, after these registers are gone; a cost's action
    // names what it reads by index (`pay_action`).
    if matches!(
        kind(v),
        Some("ReflexiveTrigger" | "CreateDelayedTrigger" | "CreateTrigger" | "PayCost")
    ) {
        return None;
    }
    if let Some(new) = new(v) {
        return Some(new);
    }
    match v {
        Value::Obj(m) => {
            let all: Vec<_> = m.iter().map(|(_, x)| map(x, new)).collect();
            all.iter().any(Option::is_some).then(|| {
                let all = m.iter().zip(all);
                Value::Obj(
                    all.map(|((k, x), n)| (k.clone(), n.unwrap_or_else(|| x.clone())))
                        .collect(),
                )
            })
        }
        Value::Arr(xs) => {
            let all: Vec<_> = xs.iter().map(|x| map(x, new)).collect();
            all.iter().any(Option::is_some).then(|| {
                let all = xs.iter().zip(all);
                Value::Arr(all.map(|(x, n)| n.unwrap_or_else(|| x.clone())).collect())
            })
        }
        _ => None,
    }
}

/// The marked copy of node `n` when it, or what it acts on, is a read of the moved set.
fn read(n: &Value, r: i64, op: &Value) -> Option<Value> {
    let (v, act) = match acted_on(n) {
        Some(v) => (v, true),
        None => (n, false),
    };
    let set: Read<'_> = parse(v)?;
    if set.of.get(EFFECT).is_some()
        || result(set.of) != Some(r)
        || !fits(n, &set, op, act, cards_only(op))
    {
        return None;
    }
    let arrivals = whole(&set) && sent_to(op) == Some("Battlefield") && kind(n) == Some("Objects");
    let of = with(set.of, EFFECT, Value::Int(i64::from(KEPT) + r));
    let marked = if arrivals {
        with(&of, ENTERED, Value::Bool(true))
    } else {
        with(&of, FAM, Value::Bool(!cards_only(op)))
    };
    Some(replace(n, set.of, &marked))
}

/// The copy of `n`, a read of the one object `op` moved as it is after the move (CR 400.7,
/// 608.2c): the object itself, a test of it, or a number of it (CR 608.2h). An object that a move
/// sent to a library is not found again.
fn one(n: &Value, r: i64, op: &Value) -> Option<Value> {
    let after = |v: &Value| {
        let a = args(v);
        kind(v) == Some("Result")
            && a.get("result").and_then(Value::int) == Some(r)
            && a.get("phase").and_then(Value::str) == Some("After")
            && matches!(a.get("index").and_then(Value::int), None | Some(0))
    };
    let a = args(n);
    let id = Value::Int(i64::from(KEPT) + r);
    let object = || a.get("object").is_some_and(after);
    let new = match kind(n)? {
        "One" if after(a) => node(KEPT_SET, id),
        "ObjectMatches" if object() => any_of(kept_where(id, a.get("filter")?)),
        "ObjectProperty" if object() => total(id, a)?,
        _ => return None,
    };
    sent_to(op).map(|_| new)
}

/// `v` with the node `of`, the very one, replaced by `new`.
fn replace(v: &Value, of: &Value, new: &Value) -> Value {
    if std::ptr::eq(v, of) {
        return new.clone();
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| (k.clone(), replace(x, of, new)))
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| replace(x, of, new)).collect()),
        _ => v.clone(),
    }
}
