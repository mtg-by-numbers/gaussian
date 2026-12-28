//! `gx-front::lower::lanes::m1_thisway`: the CHUNK-m1thisway lane's lowering:
//! what an earlier instruction of the same body did, read by a later one
//! (CR 608.2c).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `Transition { phase: Before, result: r }` over a sacrifice, a destroy or a `Move` to any zone but the battlefield | `ObjSet::Moved(i)`, `i` the mover's effect index | 608.2c, 400.7j, 608.2h |
//! | `CountObjects` of `Transition { phase: After, result: r }` over a `Move` to any zone but the battlefield | `ObjSet::Moved(i)` | 608.2c, 400.7j |
//! | `CountObjects` of `Matching { card types, Transition { phase: Before, result: r } }` over a `Move` of graveyard cards | `ObjSet::MovedWhere(i, filter)` | 608.2c, 400.7j |
//! | `Transition { phase: After, result: r }` over an exile, read by a `ReturnAfter` (also inside the one `Optional` body the exile is first in, and inside a `ReflexiveTrigger`'s own body, whose effects count from 0; `exile_read`) | `ObjSet::Moved(i)` | 610.3a, 608.2d |
//! | `InZone { zone: Exile, objects: Transition { phase: After, result: r } }` over an exile | `ObjSet::MovedWhere(i, Filter::Zone(Zone::Exile))` | 400.7, 406.1, 608.2c |
//! | `Matching { filter, Transition { .. } }` the mover's own filter implies | the same `ObjSet::Moved(i)` (the filter adds nothing) | 608.2c |
//! | `Matching { filter, Transition { phase: Before, .. } }` over a move of battlefield permanents, the tests the mover does not imply being up to three of a controller, a card type, its absence and "nontoken" (`thisway_lki`) | `ObjSet::MovedBefore(i, rest)` | 608.2h, 111.7 |
//! | `Matching { filter, Transition { phase: After, result: r } }` over a `Mill` ("a land card was milled this way") | `ObjSet::MovedWhere(i, filter)` | 608.2c, 400.7j, 701.17a |
//! | `Transition { phase: Before or After, result: r }` over a `Discard`, bare or in a `Matching { filter, .. }` | `ObjSet::Moved(i)`, or `ObjSet::MovedWhere(i, filter)` | 608.2c, 400.7j, 701.9a |
//! | the same reads inside a spree mode's own `Spell`, whose effects count from 0 (`lower::spree`) | the same | 702.172a, 608.2c |
//! | `Performed(r)` of a life loss, a life gain, a draw or damage | `Expr::Performed(i)`, `i` the mover's effect index | 608.2c, 119.3, 121.1 |
//! | `CountManaSymbols { colors, permanents you control }` | `Expr::Devotion(mask)`, bits W U B R G | 700.5 |
//!
//! The release names the earlier instruction by its `result` id; the IR names
//! it by its index in the body's effects. The shared lowering keeps no id map,
//! so the `ability` hook resolves every id of a spell, a trigger or an
//! activated ability's own body before the shared lowering runs: it finds the
//! moving instruction, lowers the prefix ending at it to learn its effect
//! index (the lowering of an instruction may be zero or several effects), and
//! A trigger with an intervening "if" (or a filtered event) has one effect before the body's: the
//! indexes the lane marks count it (`shifted`; CR 603.4).
//!
//! hands the shared lowering a copy of the ability whose nodes carry that
//! index in an `effect` member. The `set` hook then reads the member; a node
//! without one (no such instruction, a mover that is not a sacrifice, a
//! destroy or a move that stays off the battlefield, a reference inside a nested body other than an `Optional`'s or a `ReflexiveTrigger`'s own, or the "after" phase of any
//! move but an exile a `ReturnAfter` reads) refuses
//! `shape:this way source`. A `Matching` the mover's filter does not imply
//! refuses `shape:matching this way`. A devotion count over any other objects
//! refuses `shape:mana symbols`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_t4::raw;
use super::entered_ref::moved;
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::ability as lower_ability;
use crate::lower::exile_read;
use crate::lower::result_set;
use crate::lower::{Refusal, args, kind, null, shape};
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::filter::{Filter, ObjSet, Zone};
use gx_ir::value::Value as Num;

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &[
    "ObjectSet::Transition",
    "ObjectSet::TransitionWhere",
    "ObjectSet::Matching",
    "ObjectSet::InZone",
    "Expr::Performed",
    "Expr::ExcessDamage",
    "ObjectFilter::DealtExcessBy",
    "Expr::CountManaSymbols",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    triggered: Some(triggered),
    number: Some(number),
    set: Some(set),
    ..Hooks::NONE
};

/// A rewrite's answer: a replacement, `None` for no change, or a refusal.
pub(in crate::lower) type Swap<T> = Result<Option<T>, Refusal>;

/// The member a resolved node carries: the moving effect's index.
pub(in crate::lower) const EFFECT: &str = "effect";

/// An ability whose body names an earlier instruction's result: lowered from
/// a copy whose references carry the effect index; `None` for any other.
fn ability(a: &Value) -> Answer<Ability> {
    if !refers(a) {
        return None;
    }
    let mapped = || body_map_with(a, &|ins, lead| shifted(ins, lead));
    // The rewrite lowers each instruction to count it: as the trigger's body reads it (CR 603.2).
    let event = (kind(a) == Some("Triggered"))
        .then(|| crate::lower::ability::trigger_event(args(a).get("event")?).ok())
        .flatten();
    let mapped = || match &event {
        Some(e) => crate::lower::evsubj::body(e, || crate::lower::dmgtrig::body(e, mapped)),
        None => mapped(),
    };
    crate::lower::thisway_lki::with_targets(a, || match mapped() {
        Ok(Some(copy)) => Some(lowered_copy(a, &copy)),
        Ok(None) => match modal_map(a, rewrite) {
            Ok(Some(copy)) => Some(lowered_copy(a, &copy)),
            Ok(None) => None,
            Err(e) => Some(Err(e)),
        },
        Err(e) => Some(Err(e)),
    })
}

/// The shared lowering of `copy`, the rewrite of `a` whose references carry
/// their effect index; once it lowers, each member of `a` the rewrite marked
/// (a reference and the nodes holding it) whose mark the lowering read is read
/// (#3536).
pub(in crate::lower) fn lowered_copy(a: &Value, copy: &Value) -> Result<Ability, Refusal> {
    let since = crate::fields::mark();
    let lowered = lower_ability(copy);
    if lowered.is_ok() {
        crate::fields::read_rewritten(since, a, copy);
        let (ins, new) = (own_ins(a), own_ins(copy));
        crate::lower::players::willing::credit_given(since, ins, new);
        credit_steps(since, ins, new);
    }
    lowered
}

/// Credits the steps after one that became two (`took::who_drew`) or two that became one
/// (`m1p_choose::before_reflexive`), in this list and in those a "you may" holds: they line up
/// from the end.
fn credit_steps(since: crate::fields::Mark, ins: &[Value], new: &[Value]) {
    fn held(v: &Value) -> &[Value] {
        let body = args(v)
            .get("body")
            .filter(|_| kind(v) == Some("Optional"));
        body.and_then(|b| b.get("instructions")?.arr())
            .unwrap_or(&[])
    }
    for (x, y) in ins.iter().rev().zip(new.iter().rev()) {
        if ins.len() != new.len() {
            crate::fields::read_rewritten(since, x, y);
        }
        credit_steps(since, held(x), held(y));
    }
}

/// The instructions of ability `a`'s own body (through a presentation wrapper).
pub(in crate::lower) fn own_ins(a: &Value) -> &[Value] {
    if kind(a) == Some("WithPresentation") {
        return own_ins(args(a).get("ability").unwrap_or(&Value::Null));
    }
    let body = args(a).get("body").and_then(|b| b.get("instructions"));
    body.and_then(Value::arr).unwrap_or(&[])
}

/// [`lowered_copy`] of a triggered ability's arguments `x` on event `ev`.
pub(in crate::lower) fn lowered_trigger_copy(
    x: &Value,
    copy: &Value,
    ev: &Value,
) -> Result<Ability, Refusal> {
    let since = crate::fields::mark();
    let lowered = crate::lower::ability::triggered(copy, ev);
    if lowered.is_ok() {
        crate::fields::read_rewritten(since, x, copy);
    }
    lowered
}

/// A triggered ability (including each half an `AnyOf` trigger splits into,
/// `anyof::abilities`) whose own body names an earlier instruction's result.
fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    if !refers(x)
        || !null(x.get("announcement").and_then(|n| n.get("modes")))
        || crate::lower::ability::trigger_has_lead(x, ev)
    {
        return None;
    }
    let body = x.get("body").unwrap_or(&Value::Null);
    let ins = body.get("instructions").and_then(Value::arr)?;
    match rewrite(ins) {
        Ok(Some(new)) => {
            let body = with(body, "instructions", Value::Arr(new));
            Some(lowered_trigger_copy(x, &with(x, "body", body), ev))
        }
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// A modal spell's options, each mapped by `f` over its own `body.instructions`
/// (each mode is an independent body starting at effect index 0, CR 700.2).
pub(in crate::lower) fn modal_map(a: &Value, f: fn(&[Value]) -> Swap<Vec<Value>>) -> Swap<Value> {
    let x = args(a);
    match kind(a) {
        Some("WithPresentation") => {
            let inner = x.get("ability").unwrap_or(&Value::Null);
            Ok(modal_map(inner, f)?.map(|v| with(a, "args", with(x, "ability", v))))
        }
        Some("Spell" | "Triggered" | "Activated") => {
            if kind(a) == Some("Triggered")
                && (!null(x.get("intervening_if"))
                    || crate::lower::flow::filtered(x.get("event").unwrap_or(&Value::Null))
                        .is_some())
            {
                return Ok(None);
            }
            let ann = x.get("announcement").unwrap_or(&Value::Null);
            let modes = ann.get("modes").unwrap_or(&Value::Null);
            let Some(opts) = modes.get("options").and_then(Value::arr) else {
                return Ok(None);
            };
            let mut out = opts.to_vec();
            let mut changed = false;
            for opt in &mut out {
                let body = opt.get("body").unwrap_or(&Value::Null);
                let Some(ins) = body.get("instructions").and_then(Value::arr) else {
                    continue;
                };
                if let Some(new) = f(ins)? {
                    let body = with(body, "instructions", Value::Arr(new));
                    *opt = with(opt, "body", body);
                    changed = true;
                }
            }
            Ok(changed.then(|| {
                let modes = with(modes, "options", Value::Arr(out));
                let ann = with(ann, "modes", modes);
                with(a, "args", with(x, "announcement", ann))
            }))
        }
        _ => Ok(None),
    }
}

/// An `ObjectSet` that reads what an earlier instruction moved.
fn set(v: &Value) -> Answer<ObjSet> {
    if let Some(r) = result_set::read(v) {
        return Some(r);
    }
    match kind(v) {
        Some("Transition") => Some(moved(v)),
        // Marked by `look_read::rest_mark`; any other keeps its kind refusal.
        Some("TransitionWhere") if v.get(EFFECT).is_some() => Some(moved(v)),
        // A `Matching` around a reference the ability hook did not resolve.
        Some("Matching")
            if kind(args(v).get("objects").unwrap_or(&Value::Null)) == Some("Transition") =>
        {
            Some(milled(v))
        }
        // CR 400.7, 608.2c: the arrivals of a move, still on the battlefield.
        Some("InZone") if super::entered_ref::marked_in_zone(v) => {
            Some(moved(args(v).get("objects").unwrap_or(&Value::Null)))
        }
        // CR 400.7, 406.1, 121.6c, 608.2c: exiled cards still in exile, drawn cards still in hand.
        Some("InZone") => still_in(v).map(|z| {
            let t = args(v).get("objects").unwrap_or(&Value::Null);
            index(t).map(|i| ObjSet::MovedWhere(i, Box::new(Filter::Zone(z))))
        }),
        _ => None,
    }
}

/// A number that reads what an earlier instruction did, or devotion.
fn number(v: &Value) -> Answer<Num> {
    match kind(v) {
        // Of a destroy it is how many moved (`super::m1_earlier`).
        Some("Performed") if !super::m1_earlier::marked(v) => {
            Some(index(v).map(|i| Num::Expr(Box::new(Expr::Performed(i)))))
        }
        // "Each counter removed this way" is what the removal did (CR 608.2c),
        // not what the object held: unmarked, it keeps its kind refusal.
        Some("CountersRemoved") if v.get(EFFECT).is_some() => {
            Some(index(v).map(|i| Num::Expr(Box::new(Expr::Performed(i)))))
        }
        Some("ExcessDamage") if v.get(EFFECT).is_some() => Some(crate::lower::excess::number(v)),
        Some("CountManaSymbols") => Some(devotion(v)),
        _ => None,
    }
}

/// The effect index a resolved node carries.
pub(in crate::lower) fn index(v: &Value) -> Result<u8, Refusal> {
    v.get(EFFECT)
        .and_then(Value::int)
        .and_then(|i| u8::try_from(i).ok())
        .ok_or_else(|| shape("this way source"))
}

/// Devotion to the listed colours over the permanents the controller controls
/// (CR 700.5), or mana symbols of those colours across a graveyard set
/// (Chroma, CR 700.5); any other object set refuses. Also the amount of a
/// spell's own cost reduction (`crate::lower::casting`).
pub(crate) fn devotion(v: &Value) -> Result<Num, Refusal> {
    let a = args(v);
    let mut mask = 0u8;
    for c in a.get("colors").and_then(Value::arr).unwrap_or(&[]) {
        let i = ["White", "Blue", "Black", "Red", "Green"]
            .iter()
            .position(|n| c.str() == Some(n))
            .ok_or_else(|| shape("mana symbols"))?;
        mask |= 1 << i;
    }
    if mask == 0 {
        return Err(shape("mana symbols"));
    }
    let objs = a.get("objects").unwrap_or(&Value::Null);
    if yours(objs) {
        return Ok(Num::Expr(Box::new(Expr::Devotion(mask))));
    }
    if let Ok(
        s @ ObjSet::Zone {
            zone: Zone::Graveyard,
            ..
        },
    ) = crate::lower::filter::set(objs)
    {
        return Ok(Num::Expr(Box::new(Expr::ManaSymbols(mask, s))));
    }
    Err(shape("mana symbols"))
}

/// Whether `objects` is exactly "permanents you control".
fn yours(objects: &Value) -> bool {
    let a = args(objects);
    let f = a.get("filter").unwrap_or(&Value::Null);
    let who = args(f);
    kind(objects) == Some("Zone")
        && kind(a) == Some("Permanent")
        && a.get("scope")
            .and_then(|s| s.get("Shared"))
            .and_then(Value::str)
            == Some("Battlefield")
        && kind(f) == Some("ControlledBy")
        && kind(who) == Some("One")
        && kind(args(who)) == Some("AbilityController")
}

/// A `Matching` over a resolved `Transition` of a mill keeps its filter; any
/// other is unresolved.
fn milled(v: &Value) -> Result<ObjSet, Refusal> {
    let a = args(v);
    let t = a.get("objects").unwrap_or(&Value::Null);
    if t.get(EFFECT).is_none() {
        return Err(shape("this way source"));
    }
    let f = crate::lower::filter::filter(a.get("filter").unwrap_or(&Value::Null))?;
    if t.get(crate::lower::thisway_lki::BEFORE).is_some() {
        return Ok(ObjSet::MovedBefore(index(t)?, Box::new(f)));
    }
    let f = crate::lower::arrived::arrived(t, f);
    Ok(ObjSet::MovedWhere(index(t)?, Box::new(f)))
}

/// The zone of an `InZone { zone: Exile or Hand, objects: Transition }` already
/// marked with its exile's or draw's effect index.
fn still_in(v: &Value) -> Option<Zone> {
    let a = args(v);
    let zone = match a.get("zone").and_then(Value::str) {
        Some("Exile") => Zone::Exile,
        Some("Hand") => Zone::Hand,
        _ => return None,
    };
    let t = a.get("objects").filter(|t| kind(t) == Some("Transition"))?;
    (t.get(EFFECT).is_some() && args(t).get("phase").and_then(Value::str) == Some("After"))
        .then_some(zone)
}

/// Whether `v` reads what an earlier instruction did, already resolved to its effect or not.
pub(in crate::lower) fn names_result(v: &Value) -> bool {
    let inside = match v {
        Value::Obj(m) => v.get(EFFECT).is_some() || m.iter().any(|(_, x)| names_result(x)),
        Value::Arr(xs) => xs.iter().any(names_result),
        _ => false,
    };
    inside || refers(v)
}

/// Whether `v` holds an unresolved `Transition` node anywhere.
pub(in crate::lower) fn refers(v: &Value) -> bool {
    match v {
        Value::Obj(m) => {
            (matches!(kind(v), Some("Transition" | "Performed" | "CountersRemoved"))
                && v.get(EFFECT).is_none())
                || is_result_prop(v)
                || crate::lower::found_read::is_read(v)
                || crate::lower::excess::is_read(v)
                || super::m1_earlier::is_read(v)
                || result_set::is_read(v)
                || crate::lower::players::willing::gives(v)
                || m.iter().any(|(_, x)| refers(x))
        }
        Value::Arr(xs) => xs.iter().any(refers),
        _ => false,
    }
}

/// Whether `v` is `ObjectProperty { CurrentOrLastKnown, ManaValue, Result(After, index 0) }`.
fn is_result_prop(v: &Value) -> bool {
    if raw(v, "kind").and_then(Value::str) != Some("ObjectProperty") {
        return false;
    }
    let Some(a) = raw(v, "args") else { return false };
    if raw(a, "information").and_then(Value::str) != Some("CurrentOrLastKnown")
        || raw(a, "property").and_then(Value::str) != Some("ManaValue")
    {
        return false;
    }
    let Some(obj) = raw(a, "object") else { return false };
    if raw(obj, "kind").and_then(Value::str) != Some("Result") {
        return false;
    }
    let Some(ra) = raw(obj, "args") else { return false };
    raw(ra, "phase").and_then(Value::str) == Some("After")
        && raw(ra, "index").and_then(Value::int) == Some(0)
        && raw(ra, "result").and_then(Value::int).is_some()
}

/// `a` with its body's instructions replaced by `f`'s answer, when `a` is a
/// spell, a trigger or an activated ability (through a presentation wrapper)
/// whose body is its own (a modal spell: `None`). An intervening if or a
/// filtered event puts one effect before the body's: `f` is told as `lead`.
pub(in crate::lower) fn body_map_with(a: &Value, f: Rewrite) -> Swap<Value> {
    let x = args(a);
    match kind(a) {
        Some("WithPresentation") => {
            let inner = x.get("ability").unwrap_or(&Value::Null);
            Ok(body_map_with(inner, f)?.map(|v| with(a, "args", with(x, "ability", v))))
        }
        Some("Spell" | "Activated" | "Triggered") => {
            let (own, lead) = match kind(a) {
                Some("Spell") => (null(x.get("announcement").and_then(|n| n.get("modes"))), 0),
                Some("Triggered") => {
                    let ev = x.get("event").unwrap_or(&Value::Null);
                    (true, usize::from(crate::lower::ability::trigger_has_lead(x, ev)))
                }
                _ => (true, 0),
            };
            let body = x.get("body").unwrap_or(&Value::Null);
            let ins = body.get("instructions").and_then(Value::arr).filter(|_| own);
            let Some(ins) = ins else { return Ok(None) };
            Ok(f(ins, lead)?.map(|new| {
                let body = with(body, "instructions", Value::Arr(new));
                with(a, "args", with(x, "body", body))
            }))
        }
        _ => Ok(None),
    }
}

/// A rewrite of a body's instructions, given the effects before them.
pub(in crate::lower) type Rewrite<'a> = &'a dyn Fn(&[Value], usize) -> Swap<Vec<Value>>;

/// [`rewrite`] of a body that `lead` effects (an intervening "if" or a
/// filtered event, one effect) come before: each index the rewrite marks is
/// counted from the ability's first effect, so it is raised by `lead`
/// (CR 603.4, 608.2c). A body reading nothing is left alone.
pub(in crate::lower) fn shifted(ins: &[Value], lead: usize) -> Swap<Vec<Value>> {
    let each = super::choose_act::one_for_each(ins)
        .or_else(|| crate::lower::players::took::who_drew(ins))
        .or_else(|| crate::lower::players::willing::together(ins));
    let ins = each.as_deref().unwrap_or(ins);
    let Some(new) = rewrite(ins)? else {
        return Ok(None);
    };
    if lead == 0 {
        return Ok(Some(new));
    }
    let to = i64::try_from(lead).map_err(|_| shape("this way source"))?;
    Ok(Some(
        ins.iter().zip(&new).map(|(old, new)| raise(old, new, to)).collect(),
    ))
}

/// `new` with each `effect` mark `old` did not have raised by `by`.
fn raise(old: &Value, new: &Value, by: i64) -> Value {
    match (old, new) {
        (Value::Obj(o), Value::Obj(n)) => Value::Obj(
            n.iter()
                .map(|(k, x)| {
                    let before = o.iter().find(|(m, _)| m == k).map(|(_, v)| v);
                    let x = match (k.as_str(), before, x) {
                        (EFFECT, None, Value::Int(i)) => Value::Int(i + by),
                        (_, Some(b), x) => raise(b, x, by),
                        (_, None, x) => x.clone(),
                    };
                    (k.clone(), x)
                })
                .collect(),
        ),
        (Value::Arr(o), Value::Arr(n)) if o.len() == n.len() => {
            Value::Arr(o.iter().zip(n).map(|(a, b)| raise(a, b, by)).collect())
        }
        _ => new.clone(),
    }
}

/// [`body_map_with`] for a rewrite a leading condition would shift: `None`.
pub(super) fn body_map(a: &Value, f: fn(&[Value]) -> Swap<Vec<Value>>) -> Swap<Value> {
    body_map_with(a, &|ins, lead| if lead == 0 { f(ins) } else { Ok(None) })
}

/// `v` (an object) with member `k` set to `new`.
pub(in crate::lower) fn with(v: &Value, k: &str, new: Value) -> Value {
    let Value::Obj(m) = v else {
        return v.clone();
    };
    let mut m = m.clone();
    match m.iter_mut().find(|(n, _)| n == k) {
        Some((_, x)) => *x = new,
        None => m.push((k.to_owned(), new)),
    }
    Value::Obj(m)
}

/// The body's instructions with every resolvable reference marked.
fn rewrite(ins: &[Value]) -> Swap<Vec<Value>> {
    // First, since the references are resolved by lowering the instructions before them.
    let excess = crate::lower::excess::marked(ins)?;
    Ok(resolved(excess.as_deref().unwrap_or(ins))?.or(excess))
}

/// [`rewrite`] of the references the lane resolves by their places.
fn resolved(ins: &[Value]) -> Swap<Vec<Value>> {
    let mut out = ins.to_vec();
    let mut changed = false;
    for (j, inst) in ins.iter().enumerate() {
        if kind(inst) == Some("If") {
            if let Some(new) = branch(ins, j, inst)? {
                out[j] = new;
                changed = true;
            }
            continue;
        }
        // CR 608.2c: the objects a loop runs over; its body reads them by their binding.
        if kind(inst) == Some("ForEachObject") {
            let set = args(inst).get("objects").unwrap_or(&Value::Null);
            if let Some(new) = map_node(set, &mut |n| resolve(ins, j, n))? {
                out[j] = with(inst, "args", with(args(inst), "objects", new));
                changed = true;
            }
            continue;
        }
        if matches!(kind(inst), Some("Optional" | "ForEachPlayer")) {
            if let Some(new) = crate::lower::thisway_lki::optional(ins, j, inst)? {
                out[j] = new;
                changed = true;
            }
            continue;
        }
        if let Some(new) = effect_at(ins, j, inst)? {
            out[j] = new;
            changed = true;
        }
    }
    Ok(changed.then_some(out))
}

/// The `If` instruction `inst` at position `j` of `ins`: its condition and arms read the
/// body's earlier instructions.
fn branch(ins: &[Value], j: usize, inst: &Value) -> Swap<Value> {
    let mut a = args(inst).clone();
    let mut hit = false;
    let cond = a.get("condition").unwrap_or(&Value::Null);
    if let Some(new) = map_node(cond, &mut |n| resolve(ins, j, n))? {
        a = with(&a, "condition", new);
        hit = true;
    }
    for arm in ["then", "otherwise"] {
        if let Some(new) = body_arm(ins, j, a.get(arm).unwrap_or(&Value::Null), false)? {
            a = with(&a, arm, new);
            hit = true;
        }
    }
    Ok(hit.then(|| with(inst, "args", a)))
}

/// Effect instruction `inst`, read at position `j` of `ins`, with its
/// operation's references marked.
fn effect_at(ins: &[Value], j: usize, inst: &Value) -> Swap<Value> {
    if kind(inst) != Some("Effect") {
        return Ok(None);
    }
    let a = args(inst);
    let op = a.get("operation").unwrap_or(&Value::Null);
    if kind(op) == Some("ReflexiveTrigger") {
        let body = exile_read::reflexive_body(op, rewrite)?;
        let op = body.as_ref().unwrap_or(op);
        // CR 603.12, 608.2c: "when you discard a nonland card this way" asks what the
        // instruction before it did, as an `If` there would.
        let cond = args(op).get("condition").unwrap_or(&Value::Null);
        let new = match map_node(cond, &mut |n| resolve(ins, j, n))? {
            Some(c) => Some(with(op, "args", with(args(op), "condition", c))),
            None => body,
        };
        return Ok(new.map(|new| with(inst, "args", with(a, "operation", new))));
    }
    if let Some(new) = exile_read::play_cards_exiled(ins, j, op)? {
        return Ok(Some(with(inst, "args", with(a, "operation", new))));
    }
    let new = map_node(op, &mut |n| resolve(ins, j, n))?;
    Ok(new.map(|new| with(inst, "args", with(a, "operation", new))))
}

/// A nested body (`then` or `otherwise` of an `If`, or an `Optional`'s body) at
/// position `j` of `ins`, its effects' references to earlier outer instructions
/// marked. When `self_exile` is true, also marks `InZone(Exile, Transition)`
/// naming `nested[0]`'s exile at outer effect index `base` (CR 608.2c, 608.2d).
pub(in crate::lower) fn body_arm(ins: &[Value], j: usize, body: &Value, self_exile: bool) -> Swap<Value> {
    let Some(nested) = body.get("instructions").and_then(Value::arr) else {
        return Ok(None);
    };
    let mut out = nested.to_vec();
    let mut changed = false;
    let mut base = None;
    for (k, x) in out.iter_mut().enumerate() {
        // An arm in the arm reads the same earlier instructions (CR 608.2c).
        let inner = match kind(x) {
            Some("If") => branch(ins, j, x)?,
            Some("Optional" | "ForEachPlayer") => crate::lower::thisway_lki::optional(ins, j, x)?,
            _ => None,
        };
        if let Some(new) = inner.map_or_else(|| effect_at(ins, j, x), |new| Ok(Some(new)))? {
            *x = new;
            changed = true;
        } else if self_exile
            && k > 0
            && let Some(new) = exile_read::exiled_in_optional(ins, j, nested, x, &mut base)?
        {
            *x = new;
            changed = true;
        }
    }
    Ok(changed.then(|| with(body, "instructions", Value::Arr(out))))
}

/// `v` with `f`'s replacement of each node it answers for (the first node on a
/// path wins), not descending into a nested body (`instructions`): its
/// references are another body's. `None` when nothing was replaced.
pub(in crate::lower) fn map_node(v: &Value, f: &mut dyn FnMut(&Value) -> Swap<Value>) -> Swap<Value> {
    if let Some(new) = f(v)? {
        crate::fields::read(v);
        return Ok(Some(new));
    }
    match v {
        Value::Obj(m) => {
            let mut out: Option<Vec<(String, Value)>> = None;
            for (i, (k, x)) in m.iter().enumerate() {
                if k != "instructions"
                    && let Some(new) = map_node(x, f)?
                {
                    out.get_or_insert_with(|| m.clone())[i].1 = new;
                }
            }
            Ok(out.map(Value::Obj))
        }
        Value::Arr(xs) => {
            let mut out: Option<Vec<Value>> = None;
            for (i, x) in xs.iter().enumerate() {
                if let Some(new) = map_node(x, f)? {
                    out.get_or_insert_with(|| xs.clone())[i] = new;
                }
            }
            Ok(out.map(Value::Arr))
        }
        _ => Ok(None),
    }
}

/// The marked replacement of node `n`, read by instruction `j` of `ins`: a
/// `Transition` of an earlier sacrifice or destroy, or a `Matching` around one
/// whose filter that mover implies (CR 608.2c); a `Performed` of an earlier
/// life loss, life gain or draw (CR 608.2c, 119.3, 121.1). `Ok(None)` leaves the
/// node for its hook's refusal.
pub(in crate::lower) fn resolve(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    match by_place(ins, j, n)? {
        Some(m) => Ok(Some(m)),
        None => result_set::resolve(ins, j, n, by_place),
    }
}

/// [`resolve`] by the places each family reads.
fn by_place(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    if let Some(m) = crate::lower::found_read::resolve(ins, j, n)? {
        return Ok(Some(m));
    }
    if let Some(m) = super::m1_earlier::resolve(ins, j, n)? {
        return Ok(Some(m));
    }
    if let Some(m) = result_set::affected(ins, j, n)? {
        return Ok(Some(m));
    }
    if let Some(m) = milled_ref(ins, j, n)? {
        return Ok(Some(m));
    }
    if let Some(m) = result_prop(ins, j, n)? {
        return Ok(Some(m));
    }
    if let Some(m) = counted_after(ins, j, n)? {
        return Ok(Some(m));
    }
    if let Some(m) = exile_read::exiled_in_zone(ins, j, n, None)?
        .or(super::entered_ref::run(ins, j, n)?)
        .or(super::while_source::tapped_ref(ins, j, n)?)
    {
        return Ok(Some(m));
    }
    let (t, filter, movers): (&Value, Option<&Value>, &[&str]) = match kind(n) {
        Some("Transition") => (n, None, MOVERS),
        Some("Performed") => (n, None, DOERS),
        Some("CountersRemoved") => (n, None, REMOVERS),
        Some("Matching") => {
            let t = args(n).get("objects").unwrap_or(&Value::Null);
            if kind(t) != Some("Transition") {
                return Ok(None);
            }
            (
                t,
                Some(args(n).get("filter").unwrap_or(&Value::Null)),
                MOVERS,
            )
        }
        _ => return Ok(None),
    };
    // CR 610.3a: "until this leaves", the objects an exile moved, read only
    // by the return ([`returns_after`]).
    let phase = args(t).get("phase").and_then(Value::str);
    let exile = kind(n) == Some("Transition") && phase == Some("After") && returns_after(&ins[j]);
    let named = if matches!(kind(t), Some("Performed" | "CountersRemoved")) {
        Some(args(t))
    } else if phase == Some("Before") || exile {
        args(t).get("result")
    } else {
        None
    };
    let movers = if exile { EXILERS } else { movers };
    if t.get(EFFECT).is_some() {
        return Ok(None);
    }
    let Some(r) = named.and_then(Value::int) else {
        return Ok(None);
    };
    let Some((idx, op)) = mover(ins, j, r, movers)? else {
        return Ok(None);
    };
    if exile && !exiles(op) {
        return Ok(None);
    }
    if let Some(g) = filter
        && !implied(g, op)
    {
        return crate::lower::thisway_lki::match_before(n, t, g, idx, op).map(Some);
    }
    Ok(Some(with(t, EFFECT, Value::Int(idx))))
}

/// `ObjectProperty(Result(After, r), ManaValue)` where `r` is an earlier `Move`
/// of `Selected(_)` (a look's take to hand or a `ChooseObjects+Move` pair), or
/// the `ChooseObjects` right before `Move(Selected(r))`: rewrites `object` to
/// `Query(0, Transition(Before, r, effect: idx))`.
fn result_prop(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    if !is_result_prop(n) {
        return Ok(None);
    }
    let obj = raw(raw(n, "args").unwrap_or(&Value::Null), "object").unwrap_or(&Value::Null);
    let r = raw(raw(obj, "args").unwrap_or(&Value::Null), "result")
        .and_then(Value::int)
        .unwrap_or(-1);
    let Some(move_at) = result_move_at(ins, j, r) else {
        return Ok(None);
    };
    let idx = if let Some(start) = (0..move_at).find(|&k| {
        matches!(crate::lower::library::look_read::read(ins, k), Some((used, Ok(p)))
            if k + used > move_at && p.iter().any(|(name, v)| *name == "to" && v.str() == Some("Hand")))
    }) {
        i64::try_from(crate::lower::results::start(&ins[..start])?)
            .map_err(|_| shape("this way source"))?
    } else if super::m1_t12::chose(ins, move_at) {
        let Some(k) = crate::lower::results::index(&ins[..move_at - 1], &ins[..=move_at])? else {
            return Ok(None);
        };
        k
    } else {
        return Ok(None);
    };
    Ok(Some(credit_result_prop(n, r, idx)))
}

fn result_move_at(ins: &[Value], j: usize, r: i64) -> Option<usize> {
    let i = ins[..j].iter().position(|x| {
        raw(x, "kind").and_then(Value::str) == Some("Effect")
            && raw(raw(x, "args").unwrap_or(&Value::Null), "result").and_then(Value::int) == Some(r)
    })?;
    let op = raw(raw(&ins[i], "args").unwrap_or(&Value::Null), "operation")?;
    match raw(op, "kind").and_then(Value::str)? {
        "Move"
            if raw(
                raw(raw(op, "args").unwrap_or(&Value::Null), "objects").unwrap_or(&Value::Null),
                "kind",
            )
            .and_then(Value::str)
                == Some("Selected") =>
        {
            Some(i)
        }
        "ChooseObjects" if i + 1 < j && super::m1_t12::chose(ins, i + 1) => {
            let next_op = raw(raw(&ins[i + 1], "args").unwrap_or(&Value::Null), "operation")?;
            (raw(next_op, "kind").and_then(Value::str) == Some("Move")).then_some(i + 1)
        }
        _ => None,
    }
}

fn credit_result_prop(n: &Value, r: i64, idx: i64) -> Value {
    // Credit the exact leaf fields of the replaced `Result` node (#3536).
    let a = args(n);
    let rnode = a.get("object").unwrap_or(&Value::Null);
    let _ = kind(rnode);
    let ra = args(rnode);
    let _ = ra.get("index");
    let _ = ra.get("phase");
    let _ = ra.get("result");
    let q = Value::Obj(vec![
        ("kind".into(), Value::Str("Query".into())),
        (
            "args".into(),
            Value::Obj(vec![
                ("index".into(), Value::Int(0)),
                (
                    "objects".into(),
                    Value::Obj(vec![
                        ("kind".into(), Value::Str("Transition".into())),
                        (
                            "args".into(),
                            Value::Obj(vec![
                                ("phase".into(), Value::Str("Before".into())),
                                ("result".into(), Value::Int(r)),
                            ]),
                        ),
                        (EFFECT.into(), Value::Int(idx)),
                    ]),
                ),
            ]),
        ),
    ]);
    with(n, "args", with(a, "object", q))
}

/// `n` when it is a `Transition` (or `Matching` over one) naming an earlier
/// `Mill` (the "after" phase) or `Discard` (either phase): the same node with
/// the mover's effect index marked (a `Matching` keeps its filter since a mill
/// or a discard has none to imply it, CR 701.17a, 701.9a).
fn milled_ref(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let (wrapped, t) = match kind(n) {
        Some("Matching") => (true, args(n).get("objects").unwrap_or(&Value::Null)),
        Some("Transition") => (false, n),
        _ => return Ok(None),
    };
    // A mill is read after it (CR 701.17a); a discard in either phase, the
    // release writes both (CR 701.9a, 400.7j).
    let after = args(t).get("phase").and_then(Value::str) == Some("After");
    if kind(t) != Some("Transition") || t.get(EFFECT).is_some() {
        return Ok(None);
    }
    let Some(r) = args(t).get("result").and_then(Value::int) else {
        return Ok(None);
    };
    let kinds: &[&str] = if after { &["Mill", "Discard", PICKED] } else { &["Discard", PICKED] };
    let Some((idx, _)) = mover(ins, j, r, kinds)? else {
        return Ok(None);
    };
    let marked = with(t, EFFECT, Value::Int(idx));
    if wrapped {
        Ok(Some(with(n, "args", with(args(n), "objects", marked))))
    } else {
        Ok(Some(marked))
    }
}

/// `n` when it is a `CountObjects` of an "after" `Transition` (or a `Before` one
/// whose card-type filter reads a graveyard exile) naming an
/// earlier `Move` that stays off the battlefield: the same node with the
/// mover's effect index marked. Only a count reads that phase: the set form
/// captures a property as the object last existed (CR 608.2h), not the new
/// object's (CR 400.7j), so any other "after" read keeps the refusal.
fn counted_after(ins: &[Value], j: usize, n: &Value) -> Swap<Value> {
    let a = args(n);
    if kind(n) != Some("CountObjects") {
        return Ok(None);
    }
    // "for each creature card exiled this way": a `Matching` keeps its filter
    // (the set hook reads it as `MovedWhere`, CR 608.2c).
    let (filter, t) = if kind(a) == Some("Matching") {
        (
            args(a).get("filter"),
            args(a).get("objects").unwrap_or(&Value::Null),
        )
    } else {
        (None, a)
    };
    let phase = args(t).get("phase").and_then(Value::str);
    if kind(t) != Some("Transition") || t.get(EFFECT).is_some() {
        return Ok(None);
    }
    let Some(r) = args(t).get("result").and_then(Value::int) else {
        return Ok(None);
    };
    let Some((idx, op)) = mover(ins, j, r, &["Move"])? else {
        return Ok(None);
    };
    if enters(op) && !crate::lower::library::is_exile_top(op) {
        return Ok(None);
    }
    // The release writes "creature cards exiled this way" over a graveyard as
    // `Before` too: a card type test of a card in a graveyard reads the same
    // after the move (CR 400.7j), so it counts like the "after" phase.
    let same = filter.is_some_and(card_types) && from_graveyard(op);
    if phase != Some("After") && !(phase == Some("Before") && same) {
        return Ok(None);
    }
    let marked = with(t, EFFECT, Value::Int(idx));
    Ok(Some(match filter {
        Some(_) => with(n, "args", with(a, "args", with(args(a), "objects", marked))),
        None => with(n, "args", marked),
    }))
}

/// Whether `f` is card types only (an `AllOf` of `CardType` tests).
fn card_types(f: &Value) -> bool {
    atoms(f).iter().all(|a| kind(a) == Some("CardType"))
}

/// Whether a `Move`'s objects are the cards of players' graveyards.
fn from_graveyard(op_args: &Value) -> bool {
    let objects = op_args.get("objects").unwrap_or(&Value::Null);
    kind(objects) == Some("Zone")
        && args(objects)
            .get("scope")
            .and_then(|s| s.get("Players"))
            .and_then(|p| p.get("zone"))
            .and_then(Value::str)
            == Some("Graveyard")
}

/// The operations whose moved objects a `Transition` names.
const MOVERS: &[&str] = &["Sacrifice", "Destroy", "Move"];

/// Whether a mover's arguments are no move this lane reads "before": a `Move`
/// to the battlefield, or one of chosen, looked-at or observed cards (the
/// choose and look lanes pair those with their own reads).
fn enters(op_args: &Value) -> bool {
    let Some(d) = op_args.get("destination") else {
        return false;
    };
    let objects = op_args.get("objects").unwrap_or(&Value::Null);
    d.get("Battlefield").is_some()
        || (!matches!(kind(objects), Some("One" | "Zone"))
            && !crate::lower::thisway_lki::is_target_word(objects))
}

/// The operation whose moved objects a `ReturnAfter` names.
pub(in crate::lower) const EXILERS: &[&str] = &["Move"];

/// Whether instruction `inst` is a `ReturnAfter` (CR 610.3a).
fn returns_after(inst: &Value) -> bool {
    kind(args(inst).get("operation").unwrap_or(&Value::Null)) == Some("ReturnAfter")
}

/// Whether a `Move`'s arguments send its objects to exile.
pub(in crate::lower) fn exiles(op_args: &Value) -> bool {
    op_args
        .get("destination")
        .is_some_and(|d| d.get("Exile").is_some())
}

/// The operations whose amount a `Performed` names (damage: CR 120.2, 120.3a).
const DOERS: &[&str] = &["LoseLife", "GainLife", "Draw", "PayCost", "PayAnyAmount", "DealDamage", "MoveCounters"];

/// The instruction whose removed counters a later one counts.
const REMOVERS: &[&str] = &["RemoveCounters"];

/// The discard of picked cards (`super::picked_discard`).
const PICKED: &str = "DiscardObjects";

/// The one instruction of a "for each player" loop `x`, or of the "may" that is all of its
/// body, and `x` itself when it is no such loop: the loop is one effect, and what it moved is
/// what every player's pass moved (CR 101.4, 608.2c).
pub(super) fn step(x: &Value) -> &Value {
    fn only<'a>(x: &'a Value, k: &str) -> Option<&'a Value> {
        let body = args(x).get("body").filter(|_| kind(x) == Some(k))?;
        match body.get("instructions").and_then(Value::arr)? {
            [one] => Some(one),
            _ => None,
        }
    }
    let one = only(x, "ForEachPlayer").unwrap_or(x);
    if std::ptr::eq(one, x) {
        return x;
    }
    only(one, "Optional").unwrap_or(one)
}

/// The instruction before `j` whose `result` id is `r` when its operation is
/// one of `kinds` and lowers to exactly one effect (so its effect index names
/// it): that index and its operation.
pub(in crate::lower) fn mover<'a>(
    ins: &'a [Value],
    j: usize,
    r: i64,
    kinds: &[&str],
) -> Result<Option<(i64, &'a Value)>, Refusal> {
    let is = |x: &Value| {
        kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r)
    };
    let Some(i) = ins[..j].iter().position(|x| is(step(x))) else {
        return Ok(None);
    };
    let op = args(step(&ins[i])).get("operation").unwrap_or(&Value::Null);
    if !kind(op).is_some_and(|k| kinds.contains(&k)) {
        return Ok(None);
    }
    // Checked before the prefix lowers: a refusal there is not this read's.
    // A `Move` of `Selected` objects is a choice lane's pair (`m1p_choose`):
    // that lane marks its own reads.
    if (kinds == MOVERS && enters(args(op)))
        || (kinds == EXILERS && kind(args(op).get("objects").unwrap_or(&Value::Null)) == Some("Selected"))
    {
        return Ok(None);
    }
    // CR 608.2d: a discard of picked cards lowers together with its pick.
    let from = i - usize::from(kinds.contains(&PICKED) && super::m1_t12::chose(ins, i));
    Ok(crate::lower::results::index(&ins[..from], &ins[..=i])?.map(|idx| (idx, args(op))))
}

/// Whether the moving operation's own object filter implies `g`: every atom of
/// `g` (an `AllOf`'s members, or `g` itself) is an atom of the mover's filter.
fn implied(g: &Value, op_args: &Value) -> bool {
    let objects = op_args.get("objects").unwrap_or(&Value::Null);
    if kind(objects) != Some("Zone") {
        return false;
    }
    let have = atoms(args(objects).get("filter").unwrap_or(&Value::Null));
    atoms(g).iter().all(|a| have.contains(a))
}

/// A filter's conjuncts.
pub(in crate::lower) fn atoms(f: &Value) -> Vec<&Value> {
    match (kind(f), args(f).arr()) {
        (Some("AllOf"), Some(xs)) => xs.iter().collect(),
        _ => vec![f],
    }
}
