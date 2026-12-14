//! `gx-front::lower::lanes::arrive_changes`: a card chosen among those an
//! earlier destroy put into graveyards, put onto the battlefield with a
//! change to what it is (CR 608.2c, 608.2d, 400.7, 613.1d, 613.1e).
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `Destroy` (result `r`), then `ChooseObjects { player: you, count: AsManyAsCan 1, objects: the cards of every graveyard that pass a filter and `InSet(Transition { After, r })` }`, then `Move { Selected(c) -> Battlefield under you, arrival states: [Changes [..]] }` | `ChooseCards { player: You, set: MovedWhere(i, filter), n: 1, to: None }` and one `Continuous` on `Created(j)` per change set ("it's a black Zombie in addition to its other colors and types"), `i` the destroy's effect index, `j` the choice's | 608.2c, 608.2d, 400.7, 611.2c |
//!
//! The release writes "a creature card put into a graveyard this way" as a
//! zone set of graveyard cards tested for membership of the destroy's
//! transition; the IR names the destroyed cards by the destroy's effect index
//! (`ObjSet::MovedWhere`), as `m1_thisway` does for a mill. The change to the
//! arrival is a resolved effect with no end that locks the object it applies
//! to as the effect is made (CR 611.2c): the object the choice put onto the
//! battlefield (`ObjSet::Created`). Any other shape of the pair keeps the
//! refusal of its kinds.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1_thisway::{mover, with};
use crate::json::Value;
use crate::lower::ability::instructions;
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::effect::{ChooseCards, Effect};
use gx_ir::filter::{ObjSet, PlayerRef};

/// The parser kinds this lane lowers: none, the chain is [`exempt`]ed.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the census exemption of the chain's two kinds.
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// An `Effect` instruction's `(result, operation kind, operation arguments)`.
fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    Some((a.get("result").and_then(Value::int), kind(at(a, "operation"))?, args(at(a, "operation"))))
}

/// The pieces of a matched chain.
struct Chain<'a> {
    /// The destroy's effect index.
    destroyed: usize,
    /// The graveyard set with the membership test taken out.
    zone: Value,
    /// The arrival's changes.
    changes: &'a Value,
}

/// The `InSet(Transition { After, r })` conjunct of `f`'s `AllOf`, and the
/// other conjuncts.
fn split(f: &Value) -> Option<(i64, Vec<Value>)> {
    if kind(f) != Some("AllOf") {
        return None;
    }
    let mut rest = Vec::new();
    let mut named = None;
    for x in args(f).arr()? {
        let t = args(x);
        if kind(x) == Some("InSet")
            && kind(t) == Some("Transition")
            && args(t).get("phase").and_then(Value::str) == Some("After")
        {
            if named.replace(args(t).get("result").and_then(Value::int)?).is_some() {
                return None;
            }
        } else {
            rest.push(x.clone());
        }
    }
    Some((named?, rest))
}

/// Matches the chain whose choice is `ins[at]`.
fn matched(ins: &[Value], i: usize) -> Option<Chain<'_>> {
    let (Some(res), "ChooseObjects", ca) = effect_op(ins.get(i)?)? else {
        return None;
    };
    let count = at(ca, "count").obj()?;
    let one = matches!(count, [(k, n)] if k == "AsManyAsCan"
        && kind(n) == Some("Constant") && args(n).int() == Some(1));
    let objects = at(ca, "objects");
    let scope = at(at(args(objects), "scope"), "Players");
    if !one
        || kind(at(ca, "player")) != Some("AbilityController")
        || !at(ca, "constraints").arr().is_some_and(<[Value]>::is_empty)
        || kind(objects) != Some("Zone")
        || kind(at(scope, "players")) != Some("All")
        || scope.get("zone").and_then(Value::str) != Some("Graveyard")
    {
        return None;
    }
    let (r, rest) = split(at(args(objects), "filter"))?;
    let (_, op) = mover(ins, i, r, &["Destroy"]).ok()??;
    let _ = op;
    let destroyed = instructions(&ins[..ins.iter().position(|x| {
        kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r)
    })?])
    .ok()?
    .len();
    let (_, "Move", ma) = effect_op(ins.get(i + 1)?)? else {
        return None;
    };
    let sel = at(ma, "objects");
    let dest = at(at(ma, "destination"), "Battlefield");
    let arrival = at(dest, "arrival");
    let one_state = matches!(at(arrival, "states").arr(), Some([s]) if s.get("Changes").is_some());
    if kind(sel) != Some("Selected")
        || args(sel).int() != Some(res)
        || !at(ma, "qualifiers").arr().is_some_and(<[Value]>::is_empty)
        || kind(at(at(dest, "controller"), "Player")) != Some("AbilityController")
        || !null(arrival.get("controller"))
        || !at(arrival, "counters").arr().is_some_and(<[Value]>::is_empty)
        || matches!(arrival.get("tapped"), Some(Value::Bool(true)))
        || !one_state
    {
        return None;
    }
    let all = Value::Obj(vec![("kind".into(), Value::Str("AllOf".into())), ("args".into(), Value::Arr(rest))]);
    let zone = with(objects, "args", with(args(objects), "filter", all));
    Some(Chain { destroyed, zone, changes: at(&at(arrival, "states").arr()?[0], "Changes") })
}

/// The effects the chain at `ins[i]` lowers to and the instructions it uses.
pub(crate) fn run(ins: &[Value], i: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    let c = matched(ins, i)?;
    Some((2, lower(ins, i, &c)))
}

fn lower(ins: &[Value], i: usize, c: &Chain<'_>) -> Result<Vec<Effect>, Refusal> {
    let ObjSet::Zone { filter, .. } = crate::lower::filter::set(&c.zone)? else {
        return Err(shape("choose objects set"));
    };
    let idx = instructions(&ins[..i])?.len();
    let k = u8::try_from(c.destroyed).map_err(|_| shape("this way source"))?;
    let mut out = vec![Effect::ChooseCards(Box::new(ChooseCards {
        player: PlayerRef::You,
        set: ObjSet::MovedWhere(k, Box::new(filter)),
        n: 1,
        upto: false,
        to: None,
        tapped: false,
    }))];
    let s = |x: &str| Value::Str(x.into());
    let created = Value::Obj(vec![("kind".into(), s("Created")), ("args".into(), Value::Int(i64::try_from(idx).map_err(|_| shape("this way source"))?))]);
    let make = Value::Obj(vec![
        ("affected".into(), Value::Obj(vec![("Objects".into(), created)])),
        ("changes".into(), c.changes.clone()),
        ("duration".into(), s("Indefinite")),
        ("evaluation".into(), s("Snapshot")),
        ("source".into(), Value::Obj(vec![("kind".into(), s("Source"))])),
    ]);
    out.extend(crate::lower::effects::effects_of(&make)?);
    Ok(out)
}

/// Whether some instruction list under `v` starts the chain.
fn has_chain(v: &Value) -> bool {
    match v {
        Value::Arr(xs) => (0..xs.len()).any(|i| matched(xs, i).is_some()) || xs.iter().any(has_chain),
        Value::Obj(kv) => kv.iter().any(|(_, x)| has_chain(x)),
        _ => false,
    }
}

/// Whether ability `a` holds the chain, for its two kinds.
fn exempt(a: &Value, k: &str) -> bool {
    matches!(k, "Operation::ChooseObjects" | "BattlefieldState::Changes") && has_chain(a)
}
