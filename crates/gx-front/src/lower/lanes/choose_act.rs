//! `gx-front::lower::lanes::choose_act`: a player chooses `n` permanents they
//! control, then the choice moves, is destroyed, taps or untaps (CR 608.2d,
//! 609.3).
//!
//! | Instruction pair | Lowers to |
//! |---|---|
//! | `ChooseObjects { player: p, objects: battlefield Permanent set (p controls), count: AsManyAsCan n \| Exactly n }` then `Move \| Destroy \| SetTapped { Selected(r) }` | `Effect::ChooseAct { player: p, set (without the control conjunct), n, act }` |
//!
//! The set's `ControlledBy(One(p))` conjunct is taken out: the choice offers only
//! the chooser's own permanents. A set that does not say `p` controls them
//! refuses `shape:choose another player's permanents`; a later read of either
//! result (but for a "when you do" that names the act's result, which the
//! compiler decides, CR 603.12), a move onto the battlefield and a count that is not a constant keep
//! their refusals.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::ability::destination;
use crate::lower::filter::{player_ref, set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::effect::{ChooseAct, ChooseActKind, Effect};
use gx_ir::filter::ObjSet;

/// None: the pair is accepted through [`exempt`].
pub const KINDS: &[&str] = &[];

pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The result of an instruction nobody reads.
const UNUSED: i64 = 4_294_967_295;
const MAX_N: i64 = 127;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn empty(v: Option<&Value>) -> bool {
    v.is_none_or(|x| matches!(x, Value::Null) || x.arr().is_some_and(<[Value]>::is_empty))
}

fn effect_op(inst: &Value) -> Option<(i64, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int)?, kind(op)?, args(op)))
}

fn count(v: &Value) -> Option<u8> {
    let [(k, n)] = v.obj()? else { return None };
    if k != "AsManyAsCan" && k != "Exactly" {
        return None;
    }
    let n = (kind(n) == Some("Constant")).then(|| args(n).int()).flatten()?;
    (1..=MAX_N).contains(&n).then_some(n as u8)
}

struct Pair<'a> {
    player: &'a Value,
    objects: &'a Value,
    n: u8,
    act_kind: &'a str,
    act: &'a Value,
    results: (i64, i64),
}

fn matched(ins: &[Value], at: usize) -> Option<Pair<'_>> {
    let (res, "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let (r, act_kind, act) = effect_op(ins.get(at + 1)?)?;
    let sel = field(act, "objects");
    let objects = field(ca, "objects");
    let battlefield = kind(objects) == Some("Zone")
        && kind(args(objects)) == Some("Permanent")
        && field(field(args(objects), "scope"), "Shared").str() == Some("Battlefield");
    let sel_ok = kind(sel) == Some("Selected") && args(sel).int() == Some(res);
    let act_ok = match act_kind {
        "Move" => empty(act.get("qualifiers")),
        "Destroy" => true,
        "SetTapped" => matches!(act.get("tapped"), Some(Value::Bool(_))),
        _ => false,
    };
    (battlefield && sel_ok && act_ok && empty(ca.get("constraints"))).then_some(Pair {
        player: field(ca, "player"),
        objects,
        n: count(field(ca, "count"))?,
        act_kind,
        act,
        results: (r, res),
    })
}

/// Whether a node of `v` names result `r`: a selection, a transition or a
/// reflexive "when you do" of it. With `trigger_ok`, a reflexive trigger's own
/// `performed` does not count (CR 603.12: it reads that the act was done, the
/// compiler decides whether it was); what its body reads still does.
fn reads(v: &Value, r: i64, trigger_ok: bool) -> bool {
    if r == UNUSED {
        return false;
    }
    let hit = match kind(v) {
        Some("Selected") => args(v).int() == Some(r),
        Some("Transition" | "Result") => field(args(v), "result").int() == Some(r),
        Some("ReflexiveTrigger") => !trigger_ok && field(args(v), "performed").int() == Some(r),
        _ => false,
    };
    hit || match v {
        Value::Obj(m) => m.iter().any(|(_, x)| reads(x, r, trigger_ok)),
        Value::Arr(xs) => xs.iter().any(|x| reads(x, r, trigger_ok)),
        _ => false,
    }
}

/// `objects` with the `ControlledBy(One(chooser))` conjunct taken out of its
/// filter, or `None` when the filter holds none.
fn without_control(objects: &Value, chooser: &Value) -> Option<Value> {
    let zone = args(objects);
    let f = field(zone, "filter");
    let is_control = |x: &Value| {
        kind(x) == Some("ControlledBy")
            && kind(args(x)) == Some("One")
            && args(args(x)) == chooser
    };
    let rest: Vec<Value> = match kind(f) {
        Some("AllOf") => {
            let xs = args(f).arr()?;
            if !xs.iter().any(is_control) {
                return None;
            }
            xs.iter().filter(|x| !is_control(x)).cloned().collect()
        }
        _ if is_control(f) => Vec::new(),
        _ => return None,
    };
    let node = |k: &str, a: Value| Value::Obj(vec![("kind".into(), Value::Str(k.into())), ("args".into(), a)]);
    let new = match rest.len() {
        0 => node("Any", Value::Null),
        1 => rest[0].clone(),
        _ => node("AllOf", Value::Arr(rest)),
    };
    let Value::Obj(kv) = zone else { return None };
    let kv = kv
        .iter()
        .map(|(k, x)| (k.clone(), if k == "filter" { new.clone() } else { x.clone() }))
        .collect();
    Some(node("Zone", Value::Obj(kv)))
}

/// Whether any filter node of `v` is a `ControlledBy`.
fn has_control(v: &Value) -> bool {
    kind(v) == Some("ControlledBy")
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| has_control(x)),
            Value::Arr(xs) => xs.iter().any(has_control),
            _ => false,
        }
}

fn lower(p: &Pair<'_>, tail: &[Value]) -> Result<Effect, Refusal> {
    if tail.iter().any(|x| reads(x, p.results.0, true) || reads(x, p.results.1, false)) {
        return Err(shape("choose act result read"));
    }
    let player = player_ref(p.player)?;
    let refused = || shape("choose another player's permanents");
    let stripped = without_control(p.objects, p.player).ok_or_else(refused)?;
    if has_control(&stripped) {
        return Err(refused());
    }
    let act = match p.act_kind {
        "Move" => {
            let dest = field(p.act, "destination");
            if dest.get("Battlefield").is_some() {
                return Err(shape("choose act onto the battlefield"));
            }
            ChooseActKind::Move(destination(dest)?)
        }
        "Destroy" if matches!(p.act.get("regeneration"), Some(Value::Bool(false))) => {
            ChooseActKind::DestroyNoRegen
        }
        "Destroy" => ChooseActKind::Destroy,
        _ => match p.act.get("tapped") {
            Some(Value::Bool(true)) => ChooseActKind::Tap,
            _ => ChooseActKind::Untap,
        },
    };
    let set = set(&stripped)?;
    if !matches!(set, ObjSet::Zone { players: None, .. }) {
        return Err(shape("choose objects set"));
    }
    Ok(Effect::ChooseAct(Box::new(ChooseAct {
        player,
        set,
        n: p.n,
        act,
    })))
}

/// The effect the pair at `ins[at]` lowers to and the instructions it uses.
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    let p = matched(ins, at)?;
    Some((2, lower(&p, &ins[at + 2..])))
}

/// Whether the kind `k` is lowered here inside ability `a`: every
/// `ChooseObjects` is a pair [`pair`] takes.
fn exempt(a: &Value, k: &str) -> bool {
    k == "Operation::ChooseObjects" && all_paired(a)
}

fn all_paired(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        let mut i = 0;
        while i < xs.len() {
            if matches!(effect_op(&xs[i]), Some((_, "ChooseObjects", _))) {
                if matched(xs, i).is_none() {
                    return false;
                }
                i += 2;
                continue;
            }
            if !all_paired(&xs[i]) {
                return false;
            }
            i += 1;
        }
        return true;
    }
    v.obj().is_none_or(|kv| kv.iter().all(|(_, x)| all_paired(x)))
}
