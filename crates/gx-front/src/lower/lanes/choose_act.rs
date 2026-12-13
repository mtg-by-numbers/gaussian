//! `gx-front::lower::lanes::choose_act`: a player chooses `n` permanents they
//! control, then the choice moves, is destroyed, taps or untaps (CR 608.2d,
//! 609.3).
//!
//! | Instruction pair | Lowers to |
//! |---|---|
//! | `ChooseObjects { player: p, objects: battlefield Permanent set (p controls), count: AsManyAsCan n \| Exactly n }` then `Move \| Destroy \| SetTapped { Selected(r) }` | `Effect::ChooseAct { player: p, set (without the control conjunct), n, act }` |
//!
//! A second shape acts on the rest: `ChooseObjects` (or a `ForEachPlayer` of
//! `All` around one, each player choosing among what they control, CR 101.4)
//! then an act on a battlefield set that leaves out `Selected` (a `Not(InSet)`
//! or `Not(SameObject(Result))` conjunct) lowers to `Effect::ChooseRest`.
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
use gx_ir::effect::{ChooseAct, ChooseActKind, ChooseRest, Effect, RestChooser};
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

/// `objects` with the conjuncts of its filter that `is` names taken out, or
/// `None` when the filter holds none.
fn strip(objects: &Value, is: impl Fn(&Value) -> bool) -> Option<Value> {
    let zone = args(objects);
    let f = field(zone, "filter");
    let rest: Vec<Value> = match kind(f) {
        Some("AllOf") => {
            let xs = args(f).arr()?;
            if !xs.iter().any(&is) {
                return None;
            }
            xs.iter().filter(|x| !is(x)).cloned().collect()
        }
        _ if is(f) => Vec::new(),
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

/// `objects` with the `ControlledBy(One(chooser))` conjunct taken out.
fn without_control(objects: &Value, chooser: &Value) -> Option<Value> {
    strip(objects, |x| {
        kind(x) == Some("ControlledBy")
            && kind(args(x)) == Some("One")
            && args(args(x)) == chooser
    })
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
    let act = act_kind(p.act_kind, p.act)?;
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

/// What the act `act` of kind `k` does to the permanents it names.
fn act_kind(k: &str, act: &Value) -> Result<ChooseActKind, Refusal> {
    Ok(match k {
        "Move" => {
            let dest = field(act, "destination");
            if dest.get("Battlefield").is_some() {
                return Err(shape("choose act onto the battlefield"));
            }
            ChooseActKind::Move(destination(dest)?)
        }
        "Destroy" if matches!(act.get("regeneration"), Some(Value::Bool(false))) => {
            ChooseActKind::DestroyNoRegen
        }
        "Destroy" => ChooseActKind::Destroy,
        _ => match act.get("tapped") {
            Some(Value::Bool(true)) => ChooseActKind::Tap,
            _ => ChooseActKind::Untap,
        },
    })
}

/// The effect the pair at `ins[at]` lowers to and the instructions it uses.
pub(crate) fn pair(ins: &[Value], at: usize) -> Option<(usize, Result<Effect, Refusal>)> {
    if let Some(r) = matched_rest(ins, at) {
        return Some((2, lower_rest(&r, &ins[at + 2..])));
    }
    let p = matched(ins, at)?;
    Some((2, lower(&p, &ins[at + 2..])))
}

/// A choice and an act on the rest of a set (module docs).
struct Rest<'a> {
    player: &'a Value,
    each: bool,
    objects: &'a Value,
    n: u8,
    up_to: bool,
    act_kind: &'a str,
    act: &'a Value,
    res: i64,
    /// The act's set without the leave-out conjunct.
    rest: Value,
}

/// "up to n" (`true`), "as many as can" or "exactly n".
fn count_up(v: &Value) -> Option<(u8, bool)> {
    let [(k, x)] = v.obj()? else { return None };
    if k != "UpTo" {
        return count(v).map(|n| (n, false));
    }
    let n = (kind(x) == Some("Constant")).then(|| args(x).int()).flatten()?;
    (1..=MAX_N).contains(&n).then_some((n as u8, true))
}

fn battlefield(objects: &Value) -> bool {
    kind(objects) == Some("Zone")
        && kind(args(objects)) == Some("Permanent")
        && field(field(args(objects), "scope"), "Shared").str() == Some("Battlefield")
}

/// Whether `x` is "not the chosen ones" of result `res`: `Not(InSet(Selected))`
/// or `Not(SameObject(Result))`.
fn leaves_out(x: &Value, res: i64) -> bool {
    if kind(x) != Some("Not") {
        return false;
    }
    let inner = args(x);
    match kind(inner) {
        Some("InSet") => kind(args(inner)) == Some("Selected") && args(args(inner)).int() == Some(res),
        Some("SameObject") => {
            kind(args(inner)) == Some("Result") && field(args(args(inner)), "result").int() == Some(res)
        }
        _ => false,
    }
}

fn matched_rest(ins: &[Value], at: usize) -> Option<Rest<'_>> {
    let first = ins.get(at)?;
    let (each, choose) = if kind(first) == Some("ForEachPlayer") {
        let a = args(first);
        let body = field(field(a, "body"), "instructions").arr()?;
        let ok = kind(field(a, "players")) == Some("All")
            && field(a, "starting_with").is_null()
            && !matches!(a.get("in_chosen_direction"), Some(Value::Bool(true)))
            && body.len() == 1;
        (ok.then_some(true)?, body.first()?)
    } else {
        (false, first)
    };
    let (res, "ChooseObjects", ca) = effect_op(choose)? else {
        return None;
    };
    let (_, act_kind, act) = effect_op(ins.get(at + 1)?)?;
    let objects = field(ca, "objects");
    let target = field(act, "objects");
    let act_ok = match act_kind {
        "Move" => empty(act.get("qualifiers")),
        "Destroy" => true,
        "SetTapped" => matches!(act.get("tapped"), Some(Value::Bool(_))),
        _ => false,
    };
    if !(battlefield(objects) && battlefield(target) && act_ok && empty(ca.get("constraints"))) {
        return None;
    }
    let rest = strip(target, |x| leaves_out(x, res))?;
    let (n, up_to) = count_up(field(ca, "count"))?;
    Some(Rest {
        player: field(ca, "player"),
        each,
        objects,
        n,
        up_to,
        act_kind,
        act,
        res,
        rest,
    })
}

fn lower_rest(r: &Rest<'_>, tail: &[Value]) -> Result<Effect, Refusal> {
    if tail.iter().any(|x| reads(x, r.res, false)) || reads(&r.rest, r.res, false) {
        return Err(shape("choose rest result read"));
    }
    let refused = || shape("choose another player's permanents");
    let you = r.player.get("kind").is_some_and(|k| k.str() == Some("AbilityController"));
    let (chooser, pick) = match (r.each, without_control(r.objects, r.player)) {
        // Each player: the loop's own player is the chooser.
        (true, Some(p)) if kind(r.player) == Some("Bound") => (RestChooser::EachControls, p),
        (true, _) => return Err(refused()),
        (false, Some(p)) => (RestChooser::Controls(player_ref(r.player)?), p),
        (false, None) if you && !has_control(r.objects) => {
            if !r.up_to {
                return Err(shape("choose rest of any controller, not up to"));
            }
            (RestChooser::Any, r.objects.clone())
        }
        (false, None) => return Err(refused()),
    };
    if has_control(&pick) && chooser != RestChooser::Any {
        return Err(refused());
    }
    let act = act_kind(r.act_kind, r.act)?;
    let (pick, rest) = (set(&pick)?, set(&r.rest)?);
    for s in [&pick, &rest] {
        if !matches!(s, ObjSet::Zone { players: None, .. }) {
            return Err(shape("choose objects set"));
        }
    }
    Ok(Effect::ChooseRest(Box::new(ChooseRest {
        chooser,
        pick,
        rest,
        n: r.n,
        up_to: r.up_to,
        act,
    })))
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
            if matched_rest(xs, i).is_some() {
                i += 2;
                continue;
            }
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
