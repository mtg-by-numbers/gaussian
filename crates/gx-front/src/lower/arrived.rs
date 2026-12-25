//! `gx-front::lower::arrived`: "exiled this way" and "put into a graveyard this
//! way", the moved objects that reached the zone the words name (CR 608.2c,
//! 400.7j, 614.6).
//!
//! | Parser kind | Read as |
//! |---|---|
//! | `TransitionWhere { phase, result: r, from: null or Battlefield, to: Exile }`, `r` an earlier `Move` to exile (of battlefield permanents, when `from` says so) | `Transition { phase, result: r }` |
//! | `TransitionWhere { phase, result: r, from: null or Library, to: Graveyard }`, `r` an earlier `Mill` | `Transition { phase, result: r }` marked [`IN_GRAVEYARD`] |
//!
//! The plain form names the same objects there: the set a move to exile leaves
//! holds only the members that are in exile after it
//! (`gx-core::exec::sets::end_collect`). A milled card is found in any public
//! zone it went to (CR 701.17c), so the mark adds the graveyard to the filter
//! ([`arrived`]). An object a replacement sent elsewhere is in neither. A node naming any other
//! instruction, or a zone that instruction does not move between, is left as
//! it is and refuses `ObjectSet::TransitionWhere`: a destroy, a discard and a
//! sacrifice keep a redirected member in their set, so the plain form would
//! count too many.
//!
//! [`ability`] is asked before every lane, which then reads the plain form; a
//! lane that lowers its own rewrite of an ability asks again, so a move of
//! targets is read once its lane has marked them.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::lanes::Answer;
use super::lanes::m1_thisway::{exiles, lowered_copy};
use super::thisway_lki::{moves_permanents, with_targets};
use super::{args, kind};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::filter::{Filter, Zone};

/// `a` lowered with each arrival read it holds in the plain form; `None` when
/// it holds none that names a move of those zones.
pub(super) fn ability(a: &Value) -> Answer<Ability> {
    if !holds(a) {
        return None;
    }
    let mut changed = false;
    let copy = with_targets(a, || plain(a, &mut Vec::new(), &mut changed));
    changed.then(|| lowered_copy(a, &copy))
}

/// Whether `v` holds a `TransitionWhere` anywhere.
fn holds(v: &Value) -> bool {
    match v {
        Value::Obj(m) => kind(v) == Some("TransitionWhere") || m.iter().any(|(_, x)| holds(x)),
        Value::Arr(xs) => xs.iter().any(holds),
        _ => false,
    }
}

/// `v` with each arrival read in the plain form. `before` holds the
/// instructions that run before `v` in its own body and in those around it: a
/// result id is unique among them, not across a card's modes.
fn plain<'a>(v: &'a Value, before: &mut Vec<&'a Value>, changed: &mut bool) -> Value {
    match v {
        Value::Obj(m) => {
            if let Some(t) = transition(v, before) {
                *changed = true;
                return t;
            }
            let mut out = Vec::with_capacity(m.len());
            for (k, x) in m {
                let new = match x {
                    Value::Arr(ins) if k == "instructions" => body(ins, before, changed),
                    x => plain(x, before, changed),
                };
                out.push((k.clone(), new));
            }
            Value::Obj(out)
        }
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| plain(x, before, changed)).collect()),
        _ => v.clone(),
    }
}

/// A body's instructions, each read after the ones before it.
fn body<'a>(ins: &'a [Value], before: &mut Vec<&'a Value>, changed: &mut bool) -> Value {
    let at = before.len();
    let mut out = Vec::with_capacity(ins.len());
    for i in ins {
        out.push(plain(i, before, changed));
        before.push(i);
    }
    before.truncate(at);
    Value::Arr(out)
}

/// The operation of the last instruction of `before` whose result id is `r`.
fn result<'a>(before: &[&'a Value], r: &Value) -> Option<&'a Value> {
    let named = |i: &&&Value| kind(i) == Some("Effect") && args(i).get("result") == Some(r);
    let i: &'a Value = before.iter().rev().find(named)?;
    args(i).get("operation")
}

/// The lane-private member of a `Transition` over a mill whose cards must be in
/// a graveyard ("put into a graveyard this way", CR 614.6).
const IN_GRAVEYARD: &str = "in_graveyard";

/// `f` over the objects of the `Transition` `t`, with the graveyard first when
/// `t` is marked [`IN_GRAVEYARD`].
pub(super) fn arrived(t: &Value, f: Filter) -> Filter {
    if t.get(IN_GRAVEYARD).is_none() {
        return f;
    }
    Filter::AllOf(vec![Filter::Zone(Zone::Graveyard), f])
}

/// The `Transition` that names what the arrival read `n` does, when `n` is one
/// and the instruction it names moves its objects between the zones it says.
fn transition(n: &Value, before: &[&Value]) -> Option<Value> {
    if kind(n) != Some("TransitionWhere") {
        return None;
    }
    let a = args(n);
    let (phase, r) = (a.get("phase")?, a.get("result")?);
    let op = result(before, r)?;
    let (from, to) = (a.get("from")?, a.get("to")?);
    let whence = |zone: &str| from.is_null() || from.str() == Some(zone);
    let reads = match (kind(op)?, to.str()?) {
        ("Mill", "Graveyard") => whence("Library"),
        ("Move", "Exile") => {
            exiles(args(op))
                && whence("Battlefield")
                && (from.is_null() || permanents(args(op).get("objects")?, before))
        }
        _ => false,
    };
    if !reads {
        return None;
    }
    // CR 608.2c, 614.6: both were judged against the move, so read.
    crate::fields::read(from);
    crate::fields::read(to);
    let named = Value::Obj(vec![
        ("phase".into(), phase.clone()),
        ("result".into(), r.clone()),
    ]);
    let mut plain = vec![
        ("kind".into(), Value::Str("Transition".into())),
        ("args".into(), named),
    ];
    // Wrong lowering (scenario mutant): a card sent elsewhere counts too.
    if to.str() == Some("Graveyard") && !crate::toggle::on("milled-count-any-zone") {
        plain.push((IN_GRAVEYARD.into(), Value::Bool(true)));
    }
    Some(Value::Obj(plain))
}

/// Whether a move's `objects` are permanents on the battlefield: a set of
/// them, targets that are, or the pick an earlier `ChooseObjects` made there.
fn permanents(objects: &Value, before: &[&Value]) -> bool {
    if kind(objects) == Some("Selected") {
        return result(before, args(objects))
            .filter(|op| kind(op) == Some("ChooseObjects"))
            .and_then(|op| args(op).get("objects"))
            .is_some_and(moves_permanents);
    }
    moves_permanents(objects)
}
