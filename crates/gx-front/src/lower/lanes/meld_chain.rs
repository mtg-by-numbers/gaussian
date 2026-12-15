//! `gx-front::lower::lanes::meld_chain`: the choose, exile and meld of a meld
//! card's ability (CR 701.42a, 701.42b).
//!
//! | IR | Lowering | CR |
//! |---|---|---|
//! | `ChooseObjects { player: you, objects: battlefield Permanent set that names a card, count: AsManyAsCan 1 }` (`r0`), `Move { Union [One(Source), Selected(r0)] -> Exile }` (`r1`), `Meld { objects: Transition { After, r1 }, into, entry: plain }` | `Effect::Meld { objects: the set the choice is made from, into }` | 701.42a, 701.42b |
//!
//! The set holds the partner (`Filter::Named`): the exile and the meld are the
//! one effect, so no pick, source or result is left for the compiler to read.
//! The ability's own condition (the source and the named card are both yours)
//! is lowered as it is; the op itself refuses a pair that is not. A chain whose
//! `entry` is not the plain arrival, whose set names no card, or whose results
//! a later instruction reads keeps its refusal.
//!
//! Design: [11-copy-faces.md](../../../../../docs/hld/11-copy-faces.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::Hooks;
use crate::json::Value;
use crate::lower::filter::set;
use crate::lower::meld::into_name;
use crate::lower::{Refusal, args, kind};
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet};

/// None globally: `Operation::ChooseObjects` is [`exempt`] only inside a matched chain.
pub const KINDS: &[&str] = &[];

/// Census exemption hook (`triple` is called from `ability::lane_pair`).
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An `Effect` instruction's `(result, operation kind, operation arguments)`.
fn effect_op(inst: &Value) -> Option<(i64, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int)?, kind(op)?, args(op)))
}

/// `AsManyAsCan 1`: "a" card.
fn one(count: &Value) -> bool {
    let n = field(count, "AsManyAsCan");
    kind(n) == Some("Constant") && args(n).int() == Some(1)
}

/// Whether `v` is empty: absent, `null` or `[]`.
fn empty(v: Option<&Value>) -> bool {
    v.is_none_or(|x| matches!(x, Value::Null) || x.arr().is_some_and(<[Value]>::is_empty))
}

/// `Union [One(Source), Selected(r)]`: the source and the pick.
fn source_and_pick(objects: &Value, r: i64) -> bool {
    kind(objects) == Some("Union")
        && matches!(args(objects).arr(), Some([a, b])
            if kind(a) == Some("One")
                && kind(args(a)) == Some("Source")
                && kind(b) == Some("Selected")
                && args(b).int() == Some(r))
}

/// `Exile` face up, arriving plain.
fn plain_exile(destination: &Value) -> bool {
    let x = field(destination, "Exile");
    field(x, "visibility").str() == Some("FaceUp")
        && empty(field(x, "arrival").get("counters"))
        && empty(field(x, "arrival").get("states"))
}

/// Whether `f` names a card in every branch of a conjunction.
fn names(f: &Filter) -> bool {
    match f {
        Filter::Named(_) => true,
        Filter::AllOf(v) => v.iter().any(names),
        _ => false,
    }
}

/// Whether a result is read by a value: `Selected` or `Transition`.
fn reads(v: &Value, r0: i64, r1: i64) -> bool {
    match v {
        Value::Arr(xs) => xs.iter().any(|x| reads(x, r0, r1)),
        Value::Obj(kv) => {
            let id = match kind(v) {
                Some("Observed" | "Selected") => args(v).int(),
                Some("Result" | "Transition") => field(args(v), "result").int(),
                _ => None,
            };
            id.is_some_and(|i| i == r0 || i == r1) || kv.iter().any(|(_, x)| reads(x, r0, r1))
        }
        _ => false,
    }
}

fn matched(ins: &[Value], at: usize) -> Option<Result<Effect, Refusal>> {
    let (r0, "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (r1, "Move", ma) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let (_, "Meld", la) = effect_op(ins.get(at + 2)?)? else {
        return None;
    };
    let t = field(la, "objects");
    if !empty(ca.get("constraints"))
        || !one(field(ca, "count"))
        || kind(field(ca, "player")) != Some("AbilityController")
        || r0 == r1
        || !source_and_pick(field(ma, "objects"), r0)
        || !empty(ma.get("qualifiers"))
        || !plain_exile(field(ma, "destination"))
        || kind(t) != Some("Transition")
        || field(args(t), "phase").str() != Some("After")
        || field(args(t), "result").int() != Some(r1)
        || ins[at + 3..].iter().any(|x| reads(x, r0, r1))
    {
        return None;
    }
    let from = set(field(ca, "objects"));
    let lowered = into_name(la).and_then(|into| {
        let objects = from?;
        match &objects {
            ObjSet::Zone { filter, .. } if names(filter) => Ok(Effect::Meld { objects, into }),
            _ => Err(crate::lower::shape("meld set")),
        }
    });
    Some(lowered)
}

/// Lowers the chain at `ins[at..at + 3]`.
pub(crate) fn triple(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    matched(ins, at).map(|r| (3, r))
}

fn exempt(a: &Value, k: &str) -> bool {
    k == "Operation::ChooseObjects" && {
        let (mut chains, mut picks) = (0, 0);
        tally(a, &mut chains, &mut picks);
        picks > 0 && picks == chains
    }
}

fn tally(v: &Value, chains: &mut usize, picks: &mut usize) {
    match v {
        Value::Arr(xs) => {
            for i in 0..xs.len() {
                if matches!(matched(xs, i), Some(Ok(_))) {
                    *chains += 1;
                }
            }
            xs.iter().for_each(|x| tally(x, chains, picks));
        }
        Value::Obj(kv) => {
            *picks += usize::from(kind(v) == Some("ChooseObjects"));
            kv.iter().for_each(|(_, x)| tally(x, chains, picks));
        }
        _ => {}
    }
}
