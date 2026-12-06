//! `gx-front::lower::lanes::sb_split`: the cards a search found, split
//! between two places by the searcher's choice (single-blocker run 17).
//!
//! | Instructions after a `Search` into result 0 | Lowers to | CR |
//! |---|---|---|
//! | `ChooseObjects { player: you, objects: Selected(0), count: AsManyAsCan(Constant k) or Exactly(Constant k) }` into `r`, then `Move` of `Selected(r)`, then `Move` of `Selected(0)` | `Library::SplitFound { take: k, to, rest }` | 701.23a, 400.6 |
//!
//! "Search your library for up to two basic land cards, reveal those cards,
//! put one onto the battlefield tapped and the other into your hand": the
//! choice and both moves are one instruction of the IR. The [`ability`] hook
//! hands the shared lowering a copy of the ability with the three replaced
//! by one [`SPLIT`] instruction; the [`effect`] hook lowers each move as the
//! library family lowers a move of the found cards (`Library::Put`), so a
//! destination it does not put into keeps that family's refusal.
//! [`exempt`] accepts `Operation::ChooseObjects` only in an ability whose
//! every choice is such a triple; any other shape keeps its refusal by kind.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{body_map, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
use crate::lower::{Refusal, args, kind, library, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::library::{Chosen, Library};

/// The parser kinds this lane lowers (joined to `lower::lowered`): none, the
/// triple is accepted through [`exempt`] so a lone `ChooseObjects` still
/// refuses.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The one instruction kind a matched triple is rewritten to: never a parser
/// kind, so only this lane's [`effect`] hook answers for it.
const SPLIT: &str = "SbSplitFound";

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An `Effect` instruction's `(result, operation kind, operation arguments)`.
fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int), kind(op)?, args(op)))
}

/// Whether `objects` is `Selected(n)`.
fn selected(objects: &Value, n: i64) -> bool {
    kind(objects) == Some("Selected") && args(objects).int() == Some(n)
}

/// The constant `k` of an `AsManyAsCan(Constant k)` or `Exactly(Constant k)`
/// count.
fn take(count: &Value) -> Option<i64> {
    let c = count.get("AsManyAsCan").or_else(|| count.get("Exactly"))?;
    (kind(c) == Some("Constant"))
        .then(|| args(c).int())
        .flatten()
}

/// A `Move` of `Selected(n)` with no qualifiers: its arguments.
fn moves(inst: &Value, n: i64) -> Option<&Value> {
    let (_, "Move", a) = effect_op(inst)? else {
        return None;
    };
    let plain = field(a, "qualifiers")
        .arr()
        .is_some_and(<[Value]>::is_empty);
    (plain && selected(field(a, "objects"), n)).then_some(a)
}

/// The triple at `ins[at..at + 3]`, after a `Search` into result 0 earlier in
/// `ins`: the controller chooses `k` of the found cards into `r`, `Selected(r)`
/// moves, then `Selected(0)` moves. `(k, first move, second move)`.
fn matched(ins: &[Value], at: usize) -> Option<(i64, &Value, &Value)> {
    let (Some(r), "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let you = kind(field(ca, "player")) == Some("AbilityController");
    let plain = field(ca, "constraints")
        .arr()
        .is_some_and(<[Value]>::is_empty);
    if r == 0 || !you || !plain || !selected(field(ca, "objects"), 0) {
        return None;
    }
    let searched = ins
        .get(..at)?
        .iter()
        .any(|i| matches!(effect_op(i), Some((Some(0), "Search", _))));
    let k = take(field(ca, "count"))?;
    let first = moves(ins.get(at + 1)?, r)?;
    let second = moves(ins.get(at + 2)?, 0)?;
    searched.then_some((k, first, second))
}

/// `ins` with its first matched triple replaced by one [`SPLIT`] instruction
/// whose arguments carry the count and both moves.
fn rewrite(ins: &[Value]) -> Result<Option<Vec<Value>>, Refusal> {
    let Some(at) = (0..ins.len()).find(|&i| matched(ins, i).is_some()) else {
        return Ok(None);
    };
    let Some((k, first, second)) = matched(ins, at) else {
        return Ok(None);
    };
    let op = Value::Obj(vec![
        ("kind".to_owned(), Value::Str(SPLIT.to_owned())),
        (
            "args".to_owned(),
            Value::Obj(vec![
                ("take".to_owned(), Value::Int(k)),
                ("to".to_owned(), first.clone()),
                ("rest".to_owned(), second.clone()),
            ]),
        ),
    ]);
    let split = Value::Obj(vec![
        ("kind".to_owned(), Value::Str("Effect".to_owned())),
        (
            "args".to_owned(),
            Value::Obj(vec![
                ("operation".to_owned(), op),
                ("result".to_owned(), Value::Int(-1)),
            ]),
        ),
    ]);
    let mut out: Vec<Value> = ins.get(..at).unwrap_or(&[]).to_vec();
    out.push(split);
    out.extend(ins.get(at + 3..).unwrap_or(&[]).iter().cloned());
    Ok(Some(out))
}

/// An ability whose own body holds a matched triple: lowered from the
/// rewritten copy; `None` for any other.
fn ability(a: &Value) -> Answer<Ability> {
    match body_map(a, rewrite) {
        Ok(Some(copy)) => Some(lower_ability(&copy)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// One move of the triple, lowered as the library family lowers a move of
/// the found cards: `(to, tapped, controller)`.
fn put(a: &Value) -> Result<Library, Refusal> {
    let found = Value::Obj(vec![
        ("kind".to_owned(), Value::Str("Selected".to_owned())),
        ("args".to_owned(), Value::Int(0)),
    ]);
    match library::effect("Move", &with(a, "objects", found)) {
        Some(Ok(Effect::Library(l))) => Ok(*l),
        Some(Err(e)) => Err(e),
        _ => Err(shape("split found destination")),
    }
}

/// The rewritten triple (CR 701.23a, 400.6).
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == SPLIT).then(|| {
        let take = field(a, "take")
            .int()
            .and_then(|n| u8::try_from(n).ok())
            .ok_or_else(|| shape("split found count"))?;
        let Library::Put {
            from: Chosen::Selected(0),
            to,
            tapped,
            controller,
        } = put(field(a, "to"))?
        else {
            return Err(shape("split found destination"));
        };
        let Library::Put {
            from: Chosen::Selected(0),
            to: rest,
            tapped: false,
            ..
        } = put(field(a, "rest"))?
        else {
            return Err(shape("split found rest"));
        };
        Ok(Effect::Library(Box::new(Library::SplitFound {
            take,
            to,
            tapped,
            controller,
            rest,
        })))
    })
}

/// Whether every `ChooseObjects` in `v` sits in a matched triple.
fn only_in_triples(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        let mut i = 0;
        while i < xs.len() {
            if matched(xs, i).is_some() {
                i += 3;
                continue;
            }
            if xs.get(i).is_some_and(|x| !only_in_triples(x)) {
                return false;
            }
            i += 1;
        }
        return true;
    }
    kind(v) != Some("ChooseObjects")
        && v.obj()
            .is_none_or(|m| m.iter().all(|(_, x)| only_in_triples(x)))
}

/// Whether `v` holds a matched triple anywhere.
fn has_triple(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => {
            (0..xs.len()).any(|i| matched(xs, i).is_some()) || xs.iter().any(has_triple)
        }
        Value::Obj(m) => m.iter().any(|(_, x)| has_triple(x)),
        _ => false,
    }
}

/// Whether the kind `k` is lowered here inside ability `a` (CR 701.23a).
fn exempt(a: &Value, k: &str) -> bool {
    k == "Operation::ChooseObjects" && has_triple(a) && only_in_triples(a)
}
