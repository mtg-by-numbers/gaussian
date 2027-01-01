//! `gx-front::lower::result_set::kept`: what an instruction moved, kept under an id of its own for
//! the reads no effect index serves (CR 608.2c, 608.2d).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | a mover of result `r` ([`super::MOVERS`]), alone or in an arm of an `If` or an `Optional`, whose moved set a later instruction of the same list reads | `Effect::Kept(KEPT + r, mover)`; the read is `ObjSet::Moved(KEPT + r)` or `MovedWhere(KEPT + r, ..)` | 608.2c |
//! | the take onto the battlefield of a look (`library::look_read`) | as the `Move` it is: the look is kept | 608.2c, 701.20e |
//! | `Result { After, r }` of such a mover, as `One` of it, in `ObjectMatches`, in `ObjectProperty`, as what a copy is made of, or as `SameObject` of it | the kept set, a count of its members that pass, the sum over it, `ObjRef::Moved(KEPT + r)` | 608.2c, 608.2h |
//! | `Result { Before, r }`, or `Recorded { r }` as one object, `r` a mover of one target | the target itself, as it last was; after a destroy no test of it, which asks whether it was destroyed | 608.2h |
//! | the same, `r` a sacrifice of one permanent its player picks | the kept set, as for `After` | 608.2h, 701.21a |
//! | `CountObjects(Recorded(r))`, `r` a `Counter` | `Count(Moved(KEPT + r))`: those it countered | 701.6a |
//! | `Performed(r)`, `r` a `Counter` | the same count | 701.6a |
//! | `CreateDelayedTrigger` whose body counts what such a mover moved | the trigger keeps the number, `Count(Moved(KEPT + r))` | 603.7c, 608.2h |
//! | `Search` of result `r`, its cards revealed and then offered to a player by `ChooseObjects { objects: Selected(r) }` | the same, the offered set `Moved(KEPT + r)` | 701.23a, 701.20a, 608.2d |
//! | `CreateDelayedTrigger` whose body names one `Result { After, r }` of such a mover, or it still in exile | the delayed trigger holds the kept set (`m1p_delayed::held_kept`) | 603.7c, 400.7 |
//!
//! Asked last, for the reads that `m1_thisway` could not name by the index of an effect; the
//! reads of a `Result` once the body refused `shape:result after` ([`results`]). The
//! tests of which read names which objects are [`super`]'s. A mover in a loop over
//! players keeps one set, what all its passes moved; a trigger's own body reads its own results.

use super::{Read, cards_only, fits, leaves, moved_one_choice, names, parse, result, sent_to};
use crate::json::Value;
use crate::lower::ability::instructions_at;
use crate::lower::lanes::Answer;
use crate::lower::lanes::m1_thisway::{EFFECT, with};
use crate::lower::lanes::m1p_delayed::held_kept;
use crate::lower::lanes::m1p_look::LOOK;
use crate::lower::lanes::pick_set::{KEPT_SET, any_of, kept_where, node, total};
use crate::lower::lanes::shown_set::one_found;
use crate::lower::library::look_read::MOVE;
use crate::lower::players::dealt::at_least_one;
use crate::lower::results::ARMS;
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::effect::{Effect, KEPT};
use gx_ir::filter::ObjRef;

/// The member of a mover's `Effect` node that holds the id its objects are kept under.
const KEEP: &str = "keep";
/// The object reference this module makes of a `Result` that names the one object of a kept set.
pub(in crate::lower) const KEPT_ONE: &str = "KeptOne";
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
        if let Some(target) = countered(op, &list[1..], r) {
            for x in &mut list[1..] {
                if let Some(new) = map(x, &|n| of_source(n, r, &target)) {
                    crate::fields::read(x);
                    (*x, changed) = (new, true);
                }
            }
        }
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

/// The one target of the counter `op` of result `r`. Where the instructions `rest` name "that permanent", the
/// source of the one ability it countered, a target word has one place.
fn countered(op: &Value, rest: &[Value], r: i64) -> Option<Value> {
    if kind(op) != Some("Counter") {
        return None;
    }
    let one = |n: &Value| (kind(n) == Some("SourceOf") && was(args(n), r)).then(|| n.clone());
    one_target(op, usize::from(rest.iter().any(|x| map(x, &one).is_some())))
}

/// The copy of `n`, a read of the source of the one ability `target` that the counter of result `r`
/// countered, that names the target (CR 113.7a): the source itself, or "an ability of such an
/// object was countered", which asks both whether it was countered and what its source is.
fn of_source(n: &Value, r: i64, target: &Value) -> Option<Value> {
    let of = |object: Value| node("SourceOf", object);
    if kind(n) == Some("SourceOf") {
        return was(args(n), r).then(|| of(target.clone()));
    }
    let a = args(n);
    let (left, set) = (a.get("left")?, args(a.get("left")?));
    let (all, f) = (args(set).get("objects")?, args(set).get("filter")?);
    let whole = kind(all) == Some("Recorded") && args(all).int() == Some(r);
    let counts = kind(n) == Some("Compare") && kind(left) == Some("CountObjects");
    if !counts || !whole || kind(set) != Some("Matching") || kind(f) != Some("AbilityOf") {
        return None;
    }
    at_least_one(a.get("test")?).ok()?;
    let count = with(left, "args", all.clone());
    // Wrong lowering (scenario mutant): the source may be of any kind.
    if crate::toggle::on("countered-source-of-any-kind") {
        return Some(with(n, "args", with(a, "left", count)));
    }
    let object = [
        ("object".into(), of(target.clone())),
        ("filter".into(), args(f).clone()),
    ];
    let source = node("ObjectMatches", Value::Obj(object.into()));
    let both = vec![with(n, "args", with(a, "left", count)), source];
    Some(node("AllOf", Value::Arr(both)))
}

/// The instructions `rest` with each read of what the mover `by` of result `r` moved marked by its
/// id, for a lane that lowers `by`, a move of cards, itself ([`keep_as`]); `None` when no instruction reads it there.
pub(in crate::lower) fn later(rest: &[Value], r: u64, by: &Value) -> Option<Vec<Value>> {
    let r = i64::try_from(r).ok().filter(|r| IDS.contains(r))?;
    let op = args(by).get("operation").filter(|op| leaves(op))?;
    let new = |n: &Value| read(n, r, op, true).inspect(|_| crate::fields::read(n));
    let hits: Vec<_> = rest.iter().map(|x| map(x, &new)).collect();
    hits.iter().any(Option::is_some).then(|| {
        let both = rest.iter().zip(hits);
        both.map(|(x, new)| new.unwrap_or_else(|| x.clone()))
            .collect()
    })
}

/// The one effect `e` of a mover of result `r`, kept under its id.
pub(in crate::lower) fn keep_as(r: u64, e: Effect) -> Result<Effect, Refusal> {
    let id = u8::try_from(r).ok().and_then(|r| KEPT.checked_add(r));
    let id = id.ok_or_else(|| shape("kept move"))?;
    Ok(Effect::Kept(id, Box::new(e)))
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

/// [`wrap`] for a mover that lowers to the one effect `e`.
pub(in crate::lower) fn wrap_one(a: &Value, e: Effect) -> Result<Effect, Refusal> {
    let mut out = wrap(a, vec![e])?;
    out.pop().ok_or_else(|| shape("kept move"))
}

/// The result and the operation of each mover in `x`, or in the arms in it.
fn movers<'a>(x: &'a Value, out: &mut Vec<(i64, &'a Value)>) {
    let a = args(x);
    match kind(x) {
        Some("Effect") => {
            let r = a.get("result").and_then(Value::int);
            // A look is one instruction with its take, whose move onto the battlefield it names.
            let op = a.get("operation").map(|op| match kind(op) {
                Some(LOOK) => args(op).get(MOVE).unwrap_or(op),
                _ => op,
            });
            if let (Some(r), Some(op)) = (r.filter(|r| IDS.contains(r)), op)
                && (leaves(op) || matches!(kind(op), Some("Search" | "Counter" | "DiscardObjects")))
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
pub(in crate::lower) fn keep(x: &Value, r: i64) -> Value {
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

/// Whether `r` refuses a body for a `Result` with no reader of its own ([`results`] is asked next).
/// A number and a play permission name the kind they stop at, not the `Result` in it (a permission: the
/// card another player might exile, `tests/impulse_optional.rs`).
pub(in crate::lower) fn unnamed<T>(r: &Result<T, Refusal>) -> bool {
    r.as_ref().is_err_and(|e| {
        [
            "result after",
            "result before",
            "this way source",
            "delayed return",
            "rule about a player",
        ]
        .map(shape)
        .contains(e)
            || [
                "Expr::ObjectProperty",
                "EffectEvaluation::LiveObjects",
                "ObjectRef::Query",
            ]
            .contains(&e.as_str())
    })
}

/// Lowers the instructions of a body that [`unnamed`] says a read of an earlier move refuses: each
/// such read names the mover's kept set, or the target it moved, of the `places` the ability has.
/// `None` when no mover answers one.
pub(in crate::lower) fn results(ins: &[Value], places: usize) -> Answer<Vec<Effect>> {
    let named = targets_named(ins, places);
    let named = found_named(&named).unwrap_or(named);
    let list = marked_list(&named).unwrap_or(named);
    if list == ins {
        return None;
    }
    let since = crate::fields::mark();
    let out = instructions_at(&list, 0);
    if out.is_ok() {
        for (old, new) in ins.iter().zip(&list) {
            crate::fields::read_rewritten(since, old, new);
        }
    }
    Some(out)
}

/// The copy of `ins` where each `Result` after a search that one later move puts somewhere names that move:
/// the card found is where it was put (CR 400.7j, 701.23a).
fn found_named(ins: &[Value]) -> Option<Vec<Value>> {
    let id = |x: &Value| args(x).get("result").map_or(Some(0), Value::int);
    let mut list = ins.to_vec();
    let mut changed = false;
    for (at, x) in ins.iter().enumerate() {
        let op = args(x).get("operation");
        let Some(r) = id(x).filter(|_| op.and_then(kind) == Some("Search")) else {
            continue;
        };
        let puts = |x: &Value| {
            let op = args(x)
                .get("operation")
                .filter(|op| kind(op) == Some("Move"));
            op.and_then(super::picked) == Some(r)
        };
        let mut moves = (at + 1..ins.len()).filter(|&j| puts(&ins[j]));
        let (Some(j), None) = (moves.next(), moves.next()) else {
            continue;
        };
        let taken = |k: i64| list.iter().any(|x| id(x) == Some(k));
        let named = id(&list[j]).filter(|k| IDS.contains(k));
        let Some(own) = named.or_else(|| IDS.rev().find(|&k| !taken(k))) else {
            continue;
        };
        let new = |n: &Value| {
            let a = args(n);
            (kind(n) == Some("Result")
                && id(n) == Some(r)
                && a.get("phase").and_then(Value::str) == Some("After"))
            .then(|| with(n, "args", with(a, "result", Value::Int(own))))
        };
        for x in list.iter_mut().skip(j + 1) {
            if let Some(new) = map(x, &new) {
                (*x, changed) = (new, true);
            }
        }
        if changed {
            list[j] = with(
                &list[j],
                "args",
                with(args(&list[j]), "result", Value::Int(own)),
            );
        }
    }
    changed.then_some(list)
}

/// The copy of `ins` with each later name of the one target a mover of the list moved, as it was
/// before the move, turned into the target (CR 608.2h).
fn targets_named(ins: &[Value], places: usize) -> Vec<Value> {
    let mut list = ins.to_vec();
    for at in 0..list.len() {
        let mut found = Vec::new();
        let first = list.get(at).cloned().unwrap_or(Value::Null);
        // A move a player may decline tests nothing, so none in an arm.
        if kind(&first) == Some("Effect") {
            movers(&first, &mut found);
        }
        for (r, op) in found {
            // CR 701.6a: whether it was countered is asked, so the target alone is no answer.
            let Some(target) = one_target(op, places).filter(|_| leaves(op)) else {
                continue;
            };
            let tests = kind(op) == Some("Move");
            let named = |n: &Value| {
                let object = args(n).get("object");
                if !tests && kind(n) == Some("ObjectMatches") && object.is_some_and(|o| was(o, r)) {
                    // "If it was destroyed this way": the reader of the destroy answers.
                    return Some(n.clone());
                }
                was(n, r).then(|| target.clone())
            };
            for x in list.iter_mut().skip(at + 1) {
                if let Some(new) = map(x, &named) {
                    crate::fields::read(x);
                    *x = new;
                }
            }
        }
    }
    list
}

/// The one target `op` acts on: named alone, or by a word that is the only one of an ability with
/// one place for a target.
fn one_target(op: &Value, places: usize) -> Option<Value> {
    let o = args(op).get("objects")?;
    match kind(o) {
        Some("One") => Some(args(o).clone()).filter(|t| kind(t) == Some("Target")),
        Some("Targets") if places == 1 => {
            let at = [("index", Value::Int(0)), ("slot", args(o).clone())];
            let at = at.map(|(k, v)| (k.into(), v));
            Some(node("Target", Value::Obj(at.into())))
        }
        _ => None,
    }
}

/// Whether `v` names the one object the mover of result `r` moved, as it was before.
fn was(v: &Value, r: i64) -> bool {
    let a = args(v);
    a.get("result").and_then(Value::int) == Some(r)
        && match kind(v) {
            Some("Result") => {
                a.get("phase").and_then(Value::str) == Some("Before")
                    && matches!(a.get("index").and_then(Value::int), None | Some(0))
            }
            Some("Recorded") => null(a.get("by")),
            _ => false,
        }
}

/// The copy of the list `ins`, and of the lists in its arms, with each mover whose set, or one
/// object, a later instruction reads kept and the reads marked.
fn marked_list(ins: &[Value]) -> Option<Vec<Value>> {
    let mut list = ins.to_vec();
    let mut changed = false;
    for at in 0..list.len() {
        let at_first = list.get(at)?.clone();
        let mut found = Vec::new();
        movers(&at_first, &mut found);
        for (r, op) in found {
            let single = moves_one(&list, at, op);
            let new = |n: &Value| marked(n, r, op, single);
            let hits: Vec<_> = list.iter().skip(at + 1).map(|x| map(x, &new)).collect();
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

/// The marked copy of node `n` when it reads what the mover `op` of result `r` moved, `single` when
/// that is one object at most.
fn marked(n: &Value, r: i64, op: &Value, single: bool) -> Option<Value> {
    let held = held_kept(n, r, i64::from(KEPT) + r, single);
    if let Some(new) = held.or_else(|| held_number(n, r, op)) {
        return Some(new);
    }
    let of_one = (single || matches!(kind(n), Some("OwnerOf" | "SharesNameWith")))
        .then(|| one(n, r, op))
        .flatten();
    (of_one.or_else(|| read(n, r, op, cards_only(op)))).inspect(|_| crate::fields::read(n))
}

/// The instruction `n` that makes a delayed trigger, with how many objects `op` moved, which the
/// trigger keeps as a number (CR 603.7c, 608.2h), marked by the id.
fn held_number(n: &Value, r: i64, op: &Value) -> Option<Value> {
    let d = args(n)
        .get("operation")
        .filter(|_| kind(n) == Some("Effect"))?;
    let body = args(d)
        .get("body")
        .filter(|_| kind(d) == Some("CreateDelayedTrigger"))?;
    let count = |x: &Value| {
        let count = (kind(x) == Some("CountObjects")).then_some(x)?;
        read(count, r, op, cards_only(op)).inspect(|_| crate::fields::read(count))
    };
    map(body, &count).map(|new| replace(n, body, &new))
}

/// Whether the move `op` in `list[at]` moves one object at most, the one a later "it" names: one
/// object, one chosen, or the one card a reveal found (CR 608.2c).
fn moves_one(list: &[Value], at: usize, op: &Value) -> bool {
    if kind(op) == Some("Destroy") {
        return args(op).get("objects").and_then(kind) == Some("One");
    }
    if kind(op) == Some("Sacrifice") {
        let a = args(op);
        let n = a.get("choose").and_then(|c| c.get("AsManyAsCan"));
        return n.is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1))
            && a.get("players").and_then(kind) == Some("One");
    }
    let objects = args(op).get("objects").filter(|_| kind(op) == Some("Move"));
    objects.is_some_and(|o| {
        let n = args(o).get("count").filter(|_| kind(o) == Some("Take"));
        let top = n.is_some_and(|n| kind(n) == Some("Constant") && args(n).int() == Some(1));
        kind(o) == Some("One")
            || kind(o) == Some(KEPT_SET)
            || top
            || moved_one_choice(list, at, op)
            || one_found(&list[..at], o)
    })
}

/// Whether `x` is an `If` that does something when its condition is false.
fn two_ways(x: &Value) -> bool {
    let other = args(x).get("otherwise").and_then(|b| b.get("instructions"));
    kind(x) == Some("If") && other.and_then(Value::arr).is_some_and(|l| !l.is_empty())
}

/// `v` with each read of what `op`, the mover of result `r`, moved marked by the id.
fn mark(v: &Value, r: i64, op: &Value) -> Option<Value> {
    map(v, &|n| {
        read(n, r, op, cards_only(op)).inspect(|_| crate::fields::read(n))
    })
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

/// The marked copy of node `n` when it, or what it acts on, is a read of the moved set. `cards`: no
/// permanent was among what moved.
fn read(n: &Value, r: i64, op: &Value, cards: bool) -> Option<Value> {
    // CR 701.6a: "if it was countered this way" counts what the counter countered.
    if kind(n) == Some("Performed") && args(n).int() == Some(r) && kind(op) == Some("Counter") {
        return read(
            &node("CountObjects", node("Recorded", args(n).clone())),
            r,
            op,
            cards,
        );
    }
    let (v, act) = names(n);
    let set: Read<'_> = parse(v)?;
    if set.of.get(EFFECT).is_some() || result(set.of) != Some(r) || !fits(n, &set, op, act, cards) {
        return None;
    }
    let marked = super::mark(n, &set, set.of, op, (i64::from(KEPT) + r, cards));
    Some(replace(n, set.of, &marked))
}

/// The copy of `n`, a read of the one object `op` moved as it is after the move (CR 400.7,
/// 608.2c): the object itself, a test of it, or a number of it (CR 608.2h). An object that a move
/// sent to a library is not found again.
fn one(n: &Value, r: i64, op: &Value) -> Option<Value> {
    let a = args(n);
    let id = Value::Int(i64::from(KEPT) + r);
    // CR 608.2h: a sacrificed permanent is read as it last was, whichever the text says.
    let last = |v: &Value| kind(op) == Some("Sacrifice") && was(v, r);
    let object = || a.get("object").is_some_and(|o| kept_after(o, r) || last(o));
    // CR 707.2: the object a copy is made of, in the change or the recipe that names it.
    if let Some(o) = n
        .get("object")
        .filter(|o| kind(n).is_none() && kept_after(o, r))
    {
        return sent_to(op).map(|_| with(n, "object", replace(o, o, &node(KEPT_ONE, id))));
    }
    let new = match kind(n)? {
        "One" if kept_after(a, r) || kept_query_after(a, r) => node(KEPT_SET, id),
        // CR 400.7j, 608.2h: the object the move made, its owner and its name as it is now.
        k @ ("OwnerOf" | "SharesNameWith") if kept_after(a, r) => node(k, node(KEPT_ONE, id)),
        // Wrong lowering (scenario mutant, CR 608.2c): the object is not tested.
        "ObjectMatches" if object() && crate::toggle::on("moved-object-is-not-tested") => {
            any_of(kept_where(id, &node("Any", Value::Null)))
        }
        "ObjectMatches" if object() => any_of(kept_where(id, a.get("filter")?)),
        "ObjectProperty" if object() => total(id, a)?,
        // CR 608.2c: "except that card", the one object the move made, is no member of the set.
        "SameObject" if kept_after(a, r) => node("SameObject", node(KEPT_ONE, id)),
        _ => return None,
    };
    sent_to(op).map(|_| new)
}

/// Whether `v` is the result object `r` as it is after the move (CR 608.2c).
fn kept_after(v: &Value, r: i64) -> bool {
    let a = args(v);
    kind(v) == Some("Result")
        && a.get("result").and_then(Value::int) == Some(r)
        && a.get("phase").and_then(Value::str) == Some("After")
        && matches!(a.get("index").and_then(Value::int), None | Some(0))
}

/// Whether `v` queries the transition of the result object `r` after the move (CR 608.2c).
fn kept_query_after(v: &Value, r: i64) -> bool {
    let a = args(v);
    kind(v) == Some("Query")
        && a.get("objects").and_then(kind) == Some("Transition")
        && matches!(a.get("index").and_then(Value::int), None | Some(0))
        && {
            let t = args(a.get("objects").unwrap_or(&Value::Null));
            t.get("result").and_then(Value::int) == Some(r)
                && t.get("phase").and_then(Value::str) == Some("After")
        }
}

/// The object the reference `v` ([`KEPT_ONE`]) names.
pub(in crate::lower) fn object(v: &Value) -> Result<ObjRef, Refusal> {
    let id = args(v).int().and_then(|id| u8::try_from(id).ok());
    // Wrong lowering (scenario mutant, CR 608.2c): "that card" is the source.
    if crate::toggle::on("moved-object-is-the-source") {
        return Ok(ObjRef::Source);
    }
    id.map(ObjRef::Moved).ok_or_else(|| shape("kept move"))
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
