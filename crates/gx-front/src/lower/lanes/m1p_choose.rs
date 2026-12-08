//! `gx-front::lower::lanes::m1p_choose`: the M1P-19 lane's lowering, choices
//! made as an instruction resolves (CR 608.2d, 700.2).
//!
//! | Instruction pair | Lowers to | CR |
//! |---|---|---|
//! | `ChooseObjects { player: you, objects: cards of your hand, count: AnyNumber }` then `DiscardObjects { Selected(r) }` | `Effect::Discard(Discard::AnyNumber)` | 701.9b, 608.2d |
//! | `ChooseObjects { player: you, objects: battlefield Permanent set, count: AnyNumber }` then `SetTapped { Selected(r), tapped: true }` (with `CountObjects(Transition(Before, r1))` and `Not(Tapped)`) | `Effect::TapAnyNumber { set, bind }` + `Value::Bound(bind)` | 701.26a, 608.2d, 608.2c |
//! | `ChooseObjects { player: you, objects: battlefield Permanent set, count: AnyNumber \| UpTo n }` then `SetTapped { Selected(r), tapped }` (no `Transition` read) | `Effect::Tap` / `Effect::Untap` (`ObjSet::ChosenUpTo`) | 701.26a, 701.26b, 608.2d |
//! | `ChooseObjects { player: you, objects: battlefield Permanent set, count: AnyNumber \| UpTo n }` then `Move { Selected(r) -> off-battlefield dest }` | `Effect::Move(ObjSet::ChosenUpTo, dest)` | 608.2d, 400.3, 608.2c, 610.3a |
//! | `ChooseObjects { player: you, objects: battlefield Permanent set, count: AnyNumber \| UpTo n }` then `Destroy { Selected(r), regeneration }` | `Effect::Destroy` / `Effect::DestroyNoRegen` (`ObjSet::ChosenUpTo`) | 701.8a, 608.2d, 608.2c |
//! | `ChooseObjects { player: you, objects: your hand or graveyard Card set, count: AnyNumber }` then `Move { Selected(r) -> dest \| Battlefield[tapped] (you control) }` | `Effect::ChooseCards { player: You, set, n: 0, upto: true, to, tapped }` | 608.2d, 400.3, 608.2c |
//!
//! Each pair poses one pick list (`CHOOSE_OBJS` for battlefield permanents,
//! `CHOOSE_HAND` for hand or graveyard cards, CR 608.2d). A later
//! `Transition { phase: Before, result: r }` of a move, destroy or discard
//! ("then draw that many cards") is marked with the pair's effect index so
//! `m1_thisway` lowers it to `ObjSet::Moved` (CR 608.2c); for an exile pair,
//! a later `ReturnAfter` reading `Transition { phase: After, result: r }` is
//! marked too (CR 610.3a). For a tap-any-number pair whose count is read, the
//! count rewrites to `BoundValue(bind)` read from `Effect::TapAnyNumber`.
//! [`exempt`] accepts `Operation::ChooseObjects`, `Operation::DiscardObjects`
//! and `Count::AnyNumber` only when every use in the ability sits in a
//! rewritable pair.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::m1_thisway::{body_map, modal_map, with};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::{ability as lower_ability, destination, instructions};
use crate::lower::filter::set;
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::ability::Ability;
use gx_ir::discard::Discard;
use gx_ir::effect::{ChooseCards, Effect};
use gx_ir::filter::{ChosenUpTo, ObjSet, PlayerRef, PlayerSet, Zone};

/// The parser kinds this lane lowers (joined to `lower::lowered`): none, each
/// pair is accepted through [`exempt`] so a lone `ChooseObjects` still refuses.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    triggered: Some(triggered),
    effect: Some(effect),
    exempt: Some(exempt),
    ..Hooks::NONE
};

const DISCARD_ANY: &str = "M1pDiscardAny";
const TAP_ANY: &str = "M1pTapAny";
const CHOOSE_ACT: &str = "M1pChooseAct";
const CHOOSE_CARDS_ANY: &str = "M1pChooseCardsAny";
const EFFECT: &str = "effect";
/// Highest finite "up to" count `CHOOSE_OBJS` takes (`254` is `SOURCE_WORD`).
const MAX_UPTO: i64 = 253;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn empty(v: Option<&Value>) -> bool {
    v.is_none_or(|x| matches!(x, Value::Null) || x.arr().is_some_and(<[Value]>::is_empty))
}

fn effect_op(inst: &Value) -> Option<(Option<i64>, &str, &Value)> {
    if kind(inst) != Some("Effect") {
        return None;
    }
    let a = args(inst);
    let op = field(a, "operation");
    Some((a.get("result").and_then(Value::int), kind(op)?, args(op)))
}

fn controller(v: &Value) -> bool {
    match kind(v) {
        Some("AbilityController") => true,
        Some("One") => kind(args(v)) == Some("AbilityController"),
        _ => false,
    }
}

fn selected(v: &Value, res: i64) -> bool {
    kind(v) == Some("Selected") && args(v).int() == Some(res)
}

fn own_cards(objects: &Value, hand_only_any: bool) -> bool {
    let a = args(objects);
    let scope = field(field(a, "scope"), "Players");
    let zone_ok = if hand_only_any {
        field(scope, "zone").str() == Some("Hand") && kind(field(a, "filter")) == Some("Any")
    } else {
        matches!(field(scope, "zone").str(), Some("Hand" | "Graveyard"))
    };
    kind(objects) == Some("Zone")
        && kind(a) == Some("Card")
        && zone_ok
        && controller(field(scope, "players"))
}

fn bf_permanent(objects: &Value) -> bool {
    let a = args(objects);
    kind(objects) == Some("Zone")
        && kind(a) == Some("Permanent")
        && field(a, "scope").get("Shared").and_then(Value::str) == Some("Battlefield")
}

fn plain_arrival(dest: &Value) -> Option<bool> {
    let b = dest.get("Battlefield")?;
    if kind(field(field(b, "controller"), "Player")) != Some("AbilityController") {
        return None;
    }
    let arrival = field(b, "arrival");
    if !matches!(arrival.get("controller"), None | Some(Value::Null))
        || !empty(arrival.get("counters"))
        || !empty(arrival.get("states"))
    {
        return None;
    }
    match arrival.get("tapped") {
        None | Some(Value::Null | Value::Bool(false)) => Some(false),
        Some(Value::Bool(true)) => Some(true),
        Some(_) => None,
    }
}

fn any_or_upto(count: &Value) -> Option<u8> {
    if count.str() == Some("AnyNumber") {
        return Some(u8::MAX);
    }
    let n = count.get("UpTo")?;
    (kind(n) == Some("Constant"))
        .then(|| args(n).int())
        .flatten()
        .filter(|k| (1..=MAX_UPTO).contains(k))
        .map(|k| k as u8)
}

fn is_untapped(f: &Value) -> bool {
    match kind(f) {
        Some("Not") => kind(args(f)) == Some("Tapped"),
        Some("AllOf") => args(f).arr().is_some_and(|xs| xs.iter().any(is_untapped)),
        _ => false,
    }
}

fn any_node(v: &Value, pred: &dyn Fn(&Value) -> bool) -> bool {
    if pred(v) {
        return true;
    }
    match v {
        Value::Obj(m) => m.iter().any(|(_, x)| any_node(x, pred)),
        Value::Arr(xs) => xs.iter().any(|x| any_node(x, pred)),
        _ => false,
    }
}

fn map_shallow(v: &Value, f: &dyn Fn(&Value) -> Option<Value>) -> Value {
    if let Some(new) = f(v) {
        return new;
    }
    match v {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(k, x)| {
                    let x = if k == "instructions" {
                        x.clone()
                    } else {
                        map_shallow(x, f)
                    };
                    (k.clone(), x)
                })
                .collect(),
        ),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| map_shallow(x, f)).collect()),
        _ => v.clone(),
    }
}

enum Pair<'a> {
    DiscardAny { res: i64 },
    SetTapped { objects: &'a Value, n: u8, tapped: bool, res: i64 },
    MoveObjs { objects: &'a Value, n: u8, dest: &'a Value, res: i64 },
    DestroyObjs { objects: &'a Value, n: u8, regen: bool, res: i64 },
    ChooseCardsAny { objects: &'a Value, dest: &'a Value, res: i64 },
}

fn matched(ins: &[Value], at: usize) -> Option<Pair<'_>> {
    let (Some(res), "ChooseObjects", ca) = effect_op(ins.get(at)?)? else {
        return None;
    };
    if !controller(field(ca, "player")) || !empty(ca.get("constraints")) {
        return None;
    }
    let n = any_or_upto(field(ca, "count"))?;
    let objects = field(ca, "objects");
    let (r, next_k, na) = effect_op(ins.get(at + 1)?)?;
    let r = r.unwrap_or(-1);
    if !selected(field(na, "objects"), res) {
        return None;
    }
    match next_k {
        "DiscardObjects" if n == u8::MAX && own_cards(objects, true) => {
            Some(Pair::DiscardAny { res: r })
        }
        "SetTapped" if bf_permanent(objects) => {
            let Value::Bool(tapped) = *field(na, "tapped") else {
                return None;
            };
            // `UpTo(n)` + untap is already lowered by `m1_t15`.
            (tapped || n == u8::MAX).then_some(Pair::SetTapped {
                objects,
                n,
                tapped,
                res: r,
            })
        }
        "Move" if empty(na.get("qualifiers")) => {
            let dest = field(na, "destination");
            if bf_permanent(objects) && dest.get("Battlefield").is_none() {
                Some(Pair::MoveObjs {
                    objects,
                    n,
                    dest,
                    res: r,
                })
            } else if n == u8::MAX
                && own_cards(objects, false)
                && (dest.get("Battlefield").is_none() || plain_arrival(dest).is_some())
            {
                Some(Pair::ChooseCardsAny {
                    objects,
                    dest,
                    res: r,
                })
            } else {
                None
            }
        }
        "Destroy" if bf_permanent(objects) => {
            let regen = !matches!(na.get("regeneration"), Some(Value::Bool(false)));
            Some(Pair::DestroyObjs {
                objects,
                n,
                regen,
                res: r,
            })
        }
        _ => None,
    }
}

fn is_transition_of(v: &Value, r: i64, phase: Option<&str>) -> bool {
    r >= 0
        && kind(v) == Some("Transition")
        && field(args(v), "result").int() == Some(r)
        && phase.is_none_or(|p| field(args(v), "phase").str() == Some(p))
}

fn uses_transition(xs: &[Value], r: i64) -> bool {
    r >= 0 && xs.iter().any(|x| any_node(x, &|v| is_transition_of(v, r, None)))
}

fn has_reflexive_on(xs: &[Value], r: i64) -> bool {
    r >= 0
        && xs.iter().any(|x| {
            any_node(x, &|v| {
                kind(v) == Some("ReflexiveTrigger") && field(args(v), "performed").int() == Some(r)
            })
        })
}

fn only_counted_before(v: &Value, r: i64) -> bool {
    if kind(v) == Some("CountObjects") && is_transition_of(args(v), r, Some("Before")) {
        return true;
    }
    if is_transition_of(v, r, None) {
        return false;
    }
    match v {
        Value::Obj(m) => m
            .iter()
            .all(|(k, x)| k == "instructions" || only_counted_before(x, r)),
        Value::Arr(xs) => xs.iter().all(|x| only_counted_before(x, r)),
        _ => true,
    }
}

fn fresh_bind(ins: &[Value]) -> Option<u8> {
    fn collect(v: &Value, used: &mut [bool; 256]) {
        let id = if kind(v) == Some("BoundValue") {
            args(v).int()
        } else if kind(v) == Some("Effect")
            && kind(field(args(v), "operation")) == Some("BindValue")
        {
            field(args(v), "result").int()
        } else {
            None
        };
        if let Some(b) = id.and_then(|n| u8::try_from(n).ok()) {
            used[usize::from(b)] = true;
        }
        match v {
            Value::Obj(m) => m.iter().for_each(|(_, x)| collect(x, used)),
            Value::Arr(xs) => xs.iter().for_each(|x| collect(x, used)),
            _ => {}
        }
    }
    let mut used = [false; 256];
    ins.iter().for_each(|x| collect(x, &mut used));
    used.iter().position(|u| !*u).map(|i| i as u8)
}

fn can_rewrite(ins: &[Value], at: usize, p: &Pair<'_>) -> bool {
    let tail = &ins[at + 2..];
    match p {
        Pair::DiscardAny { res }
        | Pair::MoveObjs { res, .. }
        | Pair::DestroyObjs { res, .. }
        | Pair::ChooseCardsAny { res, .. } => !has_reflexive_on(tail, *res),
        Pair::SetTapped {
            objects,
            n,
            tapped,
            res,
        } => {
            !has_reflexive_on(tail, *res)
                && (!uses_transition(tail, *res)
                    || (*tapped
                        && *n == u8::MAX
                        && is_untapped(field(args(objects), "filter"))
                        && tail.iter().all(|x| only_counted_before(x, *res))
                        && fresh_bind(ins).is_some()))
        }
    }
}

fn synth(op_kind: &str, op_args: Value, result: i64) -> Value {
    let op = Value::Obj(vec![
        ("kind".into(), Value::Str(op_kind.into())),
        ("args".into(), op_args),
    ]);
    Value::Obj(vec![
        ("kind".into(), Value::Str("Effect".into())),
        (
            "args".into(),
            Value::Obj(vec![
                ("operation".into(), op),
                ("result".into(), Value::Int(result)),
            ]),
        ),
    ])
}

fn obj(pairs: Vec<(&str, Value)>) -> Value {
    Value::Obj(pairs.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

fn mark(v: &Value, r: i64, idx: i64, exile_return: bool) -> Value {
    if r < 0 {
        return v.clone();
    }
    map_shallow(v, &|n| {
        if exile_return && kind(n) == Some("ReturnAfter") {
            let o = field(args(n), "objects");
            if is_transition_of(o, r, Some("After")) {
                let marked = with(o, EFFECT, Value::Int(idx));
                return Some(with(n, "args", with(args(n), "objects", marked)));
            }
        }
        is_transition_of(n, r, Some("Before")).then(|| with(n, EFFECT, Value::Int(idx)))
    })
}

fn replace_counted(v: &Value, r: i64, bind: i64) -> Value {
    map_shallow(v, &|n| {
        (kind(n) == Some("CountObjects") && is_transition_of(args(n), r, Some("Before")))
            .then(|| obj(vec![("kind", Value::Str("BoundValue".into())), ("args", Value::Int(bind))]))
    })
}

fn rewrite(ins: &[Value]) -> Result<Option<Vec<Value>>, Refusal> {
    let mut out = Vec::with_capacity(ins.len());
    let mut i = 0;
    while i < ins.len() {
        let Some(p) = matched(ins, i).filter(|p| can_rewrite(ins, i, p)) else {
            out.push(ins[i].clone());
            i += 1;
            continue;
        };
        let idx = instructions(&out)?.len() as i64;
        let tail = &ins[i + 2..];
        match p {
            Pair::DiscardAny { res } => {
                out.push(synth(DISCARD_ANY, Value::Null, res));
                out.extend(tail.iter().map(|x| mark(x, res, idx, false)));
            }
            Pair::SetTapped { objects, res, .. } if uses_transition(tail, res) => {
                let Some(bind) = fresh_bind(ins) else {
                    return Ok(None);
                };
                let a = obj(vec![
                    ("objects", objects.clone()),
                    ("bind", Value::Int(i64::from(bind))),
                ]);
                out.push(synth(TAP_ANY, a, res));
                out.extend(tail.iter().map(|x| replace_counted(x, res, i64::from(bind))));
            }
            Pair::SetTapped {
                objects,
                n,
                tapped,
                res,
            } => {
                let verb = if tapped { "Tap" } else { "Untap" };
                let a = obj(vec![
                    ("verb", Value::Str(verb.into())),
                    ("objects", objects.clone()),
                    ("n", Value::Int(i64::from(n))),
                ]);
                out.push(synth(CHOOSE_ACT, a, res));
                out.extend(tail.iter().cloned());
            }
            Pair::MoveObjs {
                objects,
                n,
                dest,
                res,
            } => {
                let a = obj(vec![
                    ("verb", Value::Str("Move".into())),
                    ("objects", objects.clone()),
                    ("n", Value::Int(i64::from(n))),
                    ("destination", dest.clone()),
                ]);
                out.push(synth(CHOOSE_ACT, a, res));
                let exile = dest.get("Exile").is_some();
                out.extend(tail.iter().map(|x| mark(x, res, idx, exile)));
            }
            Pair::DestroyObjs {
                objects,
                n,
                regen,
                res,
            } => {
                let verb = if regen { "Destroy" } else { "DestroyNoRegen" };
                let a = obj(vec![
                    ("verb", Value::Str(verb.into())),
                    ("objects", objects.clone()),
                    ("n", Value::Int(i64::from(n))),
                ]);
                out.push(synth(CHOOSE_ACT, a, res));
                out.extend(tail.iter().map(|x| mark(x, res, idx, false)));
            }
            Pair::ChooseCardsAny { objects, dest, res } => {
                let a = obj(vec![
                    ("objects", objects.clone()),
                    ("destination", dest.clone()),
                ]);
                out.push(synth(CHOOSE_CARDS_ANY, a, res));
                if dest.get("Battlefield").is_none() {
                    out.extend(tail.iter().map(|x| mark(x, res, idx, false)));
                } else {
                    out.extend(tail.iter().cloned());
                }
            }
        }
        return Ok(Some(out));
    }
    Ok(None)
}

fn ability(a: &Value) -> Answer<Ability> {
    match body_map(a, rewrite) {
        Ok(Some(copy)) => Some(lower_ability(&copy)),
        Ok(None) => match modal_map(a, rewrite) {
            Ok(Some(copy)) => Some(lower_ability(&copy)),
            Ok(None) => None,
            Err(e) => Some(Err(e)),
        },
        Err(e) => Some(Err(e)),
    }
}

fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    if !null(x.get("intervening_if"))
        || !null(x.get("announcement").and_then(|n| n.get("modes")))
        || crate::lower::flow::filtered(ev).is_some()
    {
        return None;
    }
    let body = field(x, "body");
    let ins = field(body, "instructions").arr()?;
    match rewrite(ins) {
        Ok(Some(new)) => {
            let copy = with(x, "body", with(body, "instructions", Value::Arr(new)));
            Some(crate::lower::ability::triggered(&copy, ev))
        }
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

fn effect(k: &str, a: &Value) -> Answer<Effect> {
    match k {
        DISCARD_ANY => Some(Ok(Effect::Discard(Box::new(Discard::AnyNumber)))),
        TAP_ANY => Some(lower_tap_any(a)),
        CHOOSE_ACT => Some(lower_choose_act(a)),
        CHOOSE_CARDS_ANY => Some(lower_choose_cards_any(a)),
        _ => None,
    }
}

fn bf_set(v: &Value) -> Result<ObjSet, Refusal> {
    let s = set(v)?;
    matches!(
        s,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        }
    )
    .then_some(s)
    .ok_or_else(|| shape("choose objects set"))
}

fn lower_tap_any(a: &Value) -> Result<Effect, Refusal> {
    let bind = field(a, "bind")
        .int()
        .and_then(|n| u8::try_from(n).ok())
        .ok_or_else(|| shape("tap any bind"))?;
    Ok(Effect::TapAnyNumber {
        set: bf_set(field(a, "objects"))?,
        bind,
    })
}

fn lower_choose_act(a: &Value) -> Result<Effect, Refusal> {
    let n = field(a, "n")
        .int()
        .and_then(|v| u8::try_from(v).ok())
        .ok_or_else(|| shape("choose objects count"))?;
    let chosen = ObjSet::ChosenUpTo(Box::new(ChosenUpTo {
        player: PlayerRef::You,
        set: bf_set(field(a, "objects"))?,
        n,
    }));
    match field(a, "verb").str() {
        Some("Tap") => Ok(Effect::Tap(chosen)),
        Some("Untap") => Ok(Effect::Untap(chosen)),
        Some("Destroy") => Ok(Effect::Destroy(chosen)),
        Some("DestroyNoRegen") => Ok(Effect::DestroyNoRegen(chosen)),
        Some("Move") => Ok(Effect::Move(chosen, destination(field(a, "destination"))?)),
        _ => Err(shape("choose objects verb")),
    }
}

fn lower_choose_cards_any(a: &Value) -> Result<Effect, Refusal> {
    let s = set(field(a, "objects"))?;
    if !matches!(
        s,
        ObjSet::Zone {
            zone: Zone::Hand | Zone::Graveyard,
            players: Some(PlayerSet::One(PlayerRef::You)),
            ..
        }
    ) {
        return Err(shape("choose cards set"));
    }
    let dest = field(a, "destination");
    let (to, tapped) = match plain_arrival(dest) {
        Some(tapped) => (None, tapped),
        None if dest.get("Battlefield").is_some() => return Err(shape("choose cards dest")),
        None => (Some(destination(dest)?), false),
    };
    Ok(Effect::ChooseCards(Box::new(ChooseCards {
        player: PlayerRef::You,
        set: s,
        n: 0,
        upto: true,
        to,
        tapped,
    })))
}

fn own_bodies<'a>(a: &'a Value, out: &mut Vec<&'a [Value]>) {
    let x = args(a);
    match kind(a) {
        Some("WithPresentation") => own_bodies(field(x, "ability"), out),
        Some("Saga") => field(x, "chapters")
            .arr()
            .into_iter()
            .flatten()
            .for_each(|c| own_bodies(c, out)),
        Some("Spell") => {
            let modes = field(field(x, "announcement"), "modes");
            if modes.is_null() {
                out.extend(field(field(x, "body"), "instructions").arr());
            } else {
                for opt in field(modes, "options").arr().into_iter().flatten() {
                    out.extend(field(field(opt, "body"), "instructions").arr());
                }
            }
        }
        Some("Activated") => out.extend(field(field(x, "body"), "instructions").arr()),
        Some("Triggered")
            if null(x.get("intervening_if"))
                && crate::lower::flow::filtered(field(x, "event")).is_none() =>
        {
            out.extend(field(field(x, "body"), "instructions").arr());
        }
        _ => {}
    }
}

fn is_kind(v: &Value, k: &str) -> bool {
    match k {
        "Count::AnyNumber" => v.str() == Some("AnyNumber"),
        _ => k
            .strip_prefix("Operation::")
            .is_some_and(|op| kind(v) == Some(op)),
    }
}

fn only_in_top_pairs(v: &Value, bodies: &[&[Value]], k: &str) -> bool {
    if let Some(xs) = v.arr()
        && bodies.iter().any(|b| std::ptr::eq(*b, xs))
    {
        let (mut i, mut took) = (0, false);
        while i < xs.len() {
            if !took
                && let Some(p) = matched(xs, i).filter(|p| can_rewrite(xs, i, p))
                && (k != "Operation::DiscardObjects" || matches!(p, Pair::DiscardAny { .. }))
            {
                took = true;
                i += 2;
                continue;
            }
            if any_node(&xs[i], &|n| is_kind(n, k)) {
                return false;
            }
            i += 1;
        }
        return true;
    }
    !is_kind(v, k)
        && match v {
            Value::Obj(m) => m.iter().all(|(_, x)| only_in_top_pairs(x, bodies, k)),
            Value::Arr(xs) => xs.iter().all(|x| only_in_top_pairs(x, bodies, k)),
            _ => true,
        }
}

fn exempt(a: &Value, k: &str) -> bool {
    if !matches!(
        k,
        "Operation::ChooseObjects" | "Operation::DiscardObjects" | "Count::AnyNumber"
    ) {
        return false;
    }
    let mut bodies = Vec::new();
    own_bodies(a, &mut bodies);
    let has = bodies.iter().any(|ins| {
        (0..ins.len()).any(|i| {
            matched(ins, i).is_some_and(|p| {
                can_rewrite(ins, i, &p)
                    && (k != "Operation::DiscardObjects" || matches!(p, Pair::DiscardAny { .. }))
            })
        })
    });
    has && only_in_top_pairs(a, &bodies, k)
}
