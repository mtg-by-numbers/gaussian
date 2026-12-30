//! `gx-front::lower::lanes::m1_t12`: the M1T-12 lane's lowering: a reflexive
//! trigger, "when you do, ..." (CR 603.12).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `ReflexiveTrigger { performed: r, announcement, body, condition: null }` after the instruction whose `result` is `r` | `Effect::Reflexive { after, body }`, `after` the effect index of that instruction in the list holding the trigger, `body` lowered with the announcement's own targets | 603.12 |
//!
//! The release names the instruction whose doing fires the trigger by its
//! `result` id; the IR names it by its index among the effects of the list that
//! holds the trigger (a body, the steps of an `Optional`, an `If` arm). The
//! shared lowering keeps no id map, so the `ability` hook resolves the id of
//! every reflexive trigger in a spell, a trigger or an activated ability's own
//! body before the shared lowering runs, as the "this way" lane does
//! (`m1_thisway`): it finds the instruction, lowers the list's prefix to learn
//! its effect index (for an act that lowers together with the choice it acts
//! on, the prefix ends before the choice, CR 608.2d), and hands the shared
//! lowering a copy whose trigger carries
//! the index in an `after` member. The `effect` hook reads the member; a trigger
//! without one (no such earlier instruction, an instruction that lowers to more
//! than one effect, a trigger inside another reflexive trigger's body) refuses
//! `shape:reflexive index`. Each mode of a modal ability is a list of its
//! own, and the one effect of an intervening "if" or a filtered event before a body's raises
//! the indices of that body's own list (CR 700.2, 603.4). A condition on the trigger is read by `flow::condition` and lowers
//! to an `Effect::If` around the one trigger ([`reflexive`]).
//! A text that asks a number of what the instruction put onto the battlefield refuses
//! `shape:reflexive number of what entered` ([`enters`], [`numbers`]).
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::m1_thisway::{EFFECT, Swap, body_map_with, modal_map, with};
use crate::lower::total_word::{self, raw};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::ability::{announcement, body};
use crate::lower::modal::{shift, shift_ann};
use crate::lower::results;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::effect::{Body, Carries, Effect, TargetCount, TargetRead};
use gx_ir::flow::Cond;

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    effect: Some(effect),
    ..Hooks::NONE
};

/// The `Expr::Performed` index a reflexive trigger's body reads for what the
/// instruction it follows performed (`gx-compile` `routine::reflexive::CARRIED`).
const CARRIED: i64 = 255;

/// The member a resolved trigger carries: the index of the instruction whose
/// doing fires it.
const AFTER: &str = "after";
/// The member of one whose text names the objects that instruction moved or made, or one target of the text
/// before it, which is then the member: each is `EventSubject` in it.
pub(in crate::lower) const CARRIES: &str = "carries";

/// An ability with a reflexive trigger no index resolves: lowered from a copy
/// whose triggers carry it; `None` for any other.
fn ability(a: &Value) -> Answer<Ability> {
    match body_map_with(a, &|ins, _| Ok(told_apart(ins))) {
        Ok(Some(copy)) => {
            let since = crate::fields::mark();
            let lowered = super::m1_thisway::lowered_copy(a, &copy);
            if lowered.is_ok() {
                excess_read(since, a);
            }
            return Some(lowered);
        }
        Ok(None) => {}
        Err(e) => return Some(Err(e)),
    }
    if !refers(a) {
        return None;
    }
    let own = body_map_with(a, &marked_list);
    // CR 700.2: each mode of a modal ability is a body of its own.
    let copy = match own {
        Ok(None) => modal_map(a, mark),
        own => own,
    };
    match copy {
        Ok(Some(copy)) => Some(super::m1_thisway::lowered_copy(a, &copy)),
        Ok(None) => None,
        Err(e) => Some(Err(e)),
    }
}

/// `ins` with each "when it deals excess damage this way" (`WithReflexive`) as two instructions: its action,
/// and a trigger that waits for no instruction but asks for that damage (CR 120.10, 603.12a). `None` when
/// there is none.
fn told_apart(ins: &[Value]) -> Option<Vec<Value>> {
    let mut out: Option<Vec<Value>> = None;
    for (j, inst) in ins.iter().enumerate() {
        let two = on_excess(inst);
        if two.is_some() && out.is_none() {
            out = Some(ins[..j].to_vec());
        }
        if let Some(out) = &mut out {
            out.extend(two.map_or_else(|| vec![inst.clone()], Vec::from));
        }
    }
    out
}

/// Credits what the lowering since `since` read of each text under `v` that [`on_excess`] put in as a trigger:
/// where it names that much damage the trigger holds a member changed ([`that_much`]).
fn excess_read(since: crate::fields::Mark, v: &Value) {
    let text = || raw(raw(raw(raw(v, "operation")?, "args")?, "body")?, "args");
    let of = |v: &Value| raw(v, "result").and_then(Value::int);
    if let (Some(text), Some(r)) = (text(), of(v)) {
        crate::fields::read_rewritten(since, text, &that_much(text, r));
    }
    match v {
        Value::Obj(m) => m.iter().for_each(|(_, x)| excess_read(since, x)),
        Value::Arr(xs) => xs.iter().for_each(|x| excess_read(since, x)),
        _ => {}
    }
}

/// The two instructions of [`told_apart`] that `inst` is.
fn on_excess(inst: &Value) -> Option<[Value; 2]> {
    let node = |k: &str, a: Vec<(&str, Value)>| {
        total_word::node(k, Value::Obj(a.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()))
    };
    let x = args(inst);
    let op = x.get("operation").filter(|o| kind(o) == Some("WithReflexive"))?;
    let (action, text) = (args(op).get("action")?, args(op).get("body")?);
    let to = args(op).get("when")?.get("ExcessDamage")?;
    let text = (kind(text) == Some("Ability")).then(|| args(text).clone())?;
    if kind(&text) != Some("Spell") {
        return None;
    }
    let r = x.get("result")?.int()?;
    let to = match to.is_null() {
        true => Value::Obj(vec![("kind".into(), Value::Str("Any".into()))]),
        false => total_word::node("SameObject", to.clone()),
    };
    let zero = total_word::node("Constant", Value::Int(0));
    // Wrong compile (scenario mutant `ExcessWhenUntested`): any damage sets it off.
    let more = match crate::toggle::on("excess-when-untested") {
        true => "GreaterOrEqual",
        false => "Greater",
    };
    let more = Value::Str(more.into());
    let some = node(
        "Compare",
        vec![
            ("left", node("ExcessDamage", vec![("result", Value::Int(r)), ("to", to)])),
            ("test", node("Compare", vec![("comparison", more), ("value", zero)])),
        ],
    );
    let part = |k: &str| that_much(args(&text).get(k).unwrap_or(&Value::Null), r);
    let trigger = node(
        "ReflexiveTrigger",
        vec![
            ("announcement", part("announcement")),
            ("body", part("body")),
            ("condition", some),
            ("performed", Value::Null),
        ],
    );
    let last = with(&with(x, "operation", trigger), "result", Value::Null);
    let first = with(inst, "args", with(x, "operation", action.clone()));
    Some([first, with(inst, "args", last)])
}

/// `v` with each "that amount of excess damage" the number its trigger is put with ([`CARRIED`], CR 603.12).
fn that_much(v: &Value, r: i64) -> Value {
    if kind(v) == Some("Game") && args(v).str() == Some("ExcessDamageThisWay") {
        return with(&total_word::node("Performed", Value::Int(r)), EFFECT, Value::Int(CARRIED));
    }
    match v {
        Value::Obj(m) => Value::Obj(m.iter().map(|(k, x)| (k.clone(), that_much(x, r))).collect()),
        Value::Arr(xs) => Value::Arr(xs.iter().map(|x| that_much(x, r)).collect()),
        _ => v.clone(),
    }
}

/// The `ReflexiveTrigger` operation `op` as one that is put wherever its text is reached and `only`
/// holds, if it has no condition of its own (CR 603.12a).
pub(in crate::lower) fn waits_for_nothing(op: &Value, only: Option<Value>) -> Value {
    let a = with(args(op), AFTER, Value::Int(CARRIED));
    let plain = args(op).get("condition").is_none_or(Value::is_null);
    match only {
        Some(c) if plain => with(op, "args", with(&a, "condition", c)),
        Some(_) => op.clone(),
        None => with(op, "args", a),
    }
}

/// The trigger of the text `v` that a `WithReflexive` puts behind its action, put wherever it is reached
/// (CR 603.12a): its `Program`, with no targets.
pub(in crate::lower) fn program(v: &Value) -> Result<Effect, Refusal> {
    if kind(v) != Some("Program") {
        return Err(shape("reflexive program"));
    }
    own(&Value::Obj(vec![
        (AFTER.into(), Value::Int(CARRIED)),
        ("body".into(), args(v).clone()),
    ]))
}

/// A `ReflexiveTrigger` operation: its effect.
fn effect(k: &str, a: &Value) -> Answer<Effect> {
    (k == "ReflexiveTrigger").then(|| reflexive(a))
}

/// The non-constant, non-`AnnouncedX` `UpTo(<expr>)` count of target spec `t`, if any.
fn read_expr(t: &Value) -> Option<&Value> {
    let c = raw(raw(t, "count")?, "UpTo")?;
    let k = raw(c, "kind")?.str()?;
    (k != "Constant" && k != "AnnouncedX").then_some(c)
}

/// Lowers a reflexive trigger's announcement + body when its last target spec is
/// an "up to `<read expr>` target" (`max` its number) or an "any number of target" object word whose
/// effects `xrun::gathers` reads as one run word (CR 601.2c, 603.12, 115.1d).
fn reflexive_run(
    ann: &Value,
    bd: &Value,
    max: Option<gx_ir::value::Value>,
) -> Option<Result<Body, Refusal>> {
    let (t, others) = raw(ann, "targets")?.arr()?.split_last()?;
    let at = others.len();
    let p = i64::try_from(at).ok()?;
    let place = u8::try_from(at).ok()?;
    let plain = |k: &str| raw(t, k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    // CR 601.2c: one total or comparison of the picks. A reflexive trigger announces no X (CR 603.12).
    let total = crate::lower::xrun::summed(t, true).filter(|_| max.is_none());
    let obj_ok = raw(t, "kind").and_then(|k| raw(k, "Object")).is_some()
        && raw(t, "slot").and_then(Value::int) == Some(p)
        && plain("chooser")
        && (plain("constraints") || total.is_some())
        && plain("distribute")
        && match &max {
            Some(_) => read_expr(t).is_some(),
            None => raw(t, "count").and_then(Value::str) == Some("AnyNumber"),
        };
    if !obj_ok || !others.iter().enumerate().all(|(i, o)| crate::lower::xrun::one(o, i)) {
        return None;
    }
    let mut spec = t.clone();
    *total_word::field_mut(&mut spec, "count")? = Value::Null;
    if total.is_some() {
        *total_word::field_mut(&mut spec, "constraints")? = Value::Null;
    }
    let mut specs = others.to_vec();
    specs.push(spec);
    let (mut ann_copy, mut bd_copy) = (ann.clone(), bd.clone());
    *total_word::field_mut(&mut ann_copy, "targets")? = Value::Arr(specs);
    crate::lower::xrun::rewrite(&mut bd_copy, p);
    let since = crate::fields::mark();
    let mut targets = match announcement(Some(&ann_copy)) {
        Ok(ts) => ts,
        Err(e) => return Some(Err(e)),
    };
    let mut places = vec![None; at];
    places.push(Some(0));
    if let Err(e) = total_word::mark(&mut targets, &places) {
        return Some(Err(e));
    }
    let mut out = match body(Some(&bd_copy), targets) {
        Ok(b) => b,
        Err(e) => return Some(Err(e)),
    };
    if !crate::lower::xrun::gathers(&out.effects, out.targets.get(at), place) {
        return None;
    }
    out.counts.push(TargetCount {
        start: place,
        places: 1,
        min_x: false,
        max_x: false,
    });
    crate::lower::xrun::row(&mut out, total, place);
    out.read = max.map(|max| TargetRead {
        start: place,
        places: 1,
        max,
    });
    // #3536: the rewritten copy lowered in the trigger's place; credit its reads.
    crate::fields::read_rewritten(since, ann, &ann_copy);
    crate::fields::read_rewritten(since, bd, &bd_copy);
    Some(Ok(out))
}

/// Replaces a reflexive trigger's one `UpTo(<read expr>)` target spec with
/// `UpTo(Constant room)` so `modeword::spread_mode` can spread it across the
/// remaining places of eight, returning `(ann_copy, spec_index, start, room)`.
fn reflexive_read_spread(ann: &Value) -> Option<(Value, usize, u8, u8)> {
    if !raw(ann, "modes").is_none_or(Value::is_null) {
        return None;
    }
    let specs = raw(ann, "targets")?.arr()?;
    let s = specs.iter().position(|t| read_expr(t).is_some())?;
    let allow = total_word::Allow {
        per_player: true,
        fixed: true,
        var: false,
        any_only: true,
        totals: false,
    };
    let sum = |r: core::ops::Range<usize>| r.map(|i| total_word::fixed_places(specs, i, allow)).sum::<usize>();
    let (before, after) = (sum(0..s), sum(s + 1..specs.len()));
    let room = total_word::MAX_TARGETS.checked_sub(before + after).filter(|&r| r > 0)?;
    let mut ann_copy = ann.clone();
    let Value::Arr(ts) = total_word::field_mut(&mut ann_copy, "targets")? else {
        return None;
    };
    let count = total_word::field_mut(ts.get_mut(s)?, "count")?;
    *count = Value::Obj(vec![(
        "UpTo".into(),
        total_word::node("Constant", Value::Int(room as i64)),
    )]);
    Some((ann_copy, s, u8::try_from(before).ok()?, u8::try_from(room).ok()?))
}

/// CR 603.12: the controller's trigger, with its own targets, after the
/// instruction `after` was performed.
fn reflexive(a: &Value) -> Result<Effect, Refusal> {
    let c = a.get("condition").unwrap_or(&Value::Null);
    if c.is_null() {
        return trigger(a);
    }
    let cond = crate::lower::flow::condition(c)?;
    let mut then = trigger(a)?;
    // CR 603.4: "when you do, if ..." is asked again as the trigger resolves; what was
    // done "this way" is part of what the trigger waits for and is asked once.
    if !super::m1_thisway::names_result(c)
        && let Effect::Reflexive { body, .. } = &mut then
    {
        let effects = core::mem::take(&mut body.effects);
        body.effects = vec![asked(cond.clone(), effects)];
    }
    Ok(asked(cond, vec![then]))
}

/// `then` when `cond` holds, and nothing otherwise.
fn asked(cond: Cond, then: Vec<Effect>) -> Effect {
    Effect::If {
        cond,
        then,
        otherwise: vec![],
    }
}

/// The trigger of `a` without its condition. Its targets are numbered on from those of the
/// ability that makes it, and in the IR from 0 as its own (CR 603.12, 603.3d). A text that names
/// a target of that ability has no number here and is refused.
fn trigger(a: &Value) -> Result<Effect, Refusal> {
    if a.get(CARRIES).is_none() {
        return own(a);
    }
    // The objects taken along are its event's, whatever the event of the ability around it was.
    let of_it = gx_ir::ability::TriggerEvent::Explores(gx_ir::filter::Filter::Any);
    let mut e = crate::lower::evsubj::body(&of_it, || own(a))?;
    if let Effect::Reflexive { body, .. } = &mut e {
        body.carries = match a.get(CARRIES) {
            Some(Value::Bool(_)) | None => Carries::Done,
            Some(o) => Carries::Object(crate::lower::filter::obj_ref(o)?),
        };
    }
    Ok(e)
}

/// [`trigger`] of a text that names no event of its own.
fn own(a: &Value) -> Result<Effect, Refusal> {
    let first = raw(a, "announcement")
        .and_then(|n| raw(n, "targets")?.arr()?.first()?.get("slot")?.int())
        .filter(|&s| s > 0);
    let Some(first) = first else {
        return numbered(a);
    };
    let mut copy = a.clone();
    if let Some(ann) = total_word::field_mut(&mut copy, "announcement") {
        *ann = shift_ann(ann, -first);
        if let Some(Value::Arr(specs)) = total_word::field_mut(ann, "targets") {
            for slot in specs.iter_mut().filter_map(|t| total_word::field_mut(t, "slot")) {
                *slot = Value::Int(slot.int().unwrap_or(0) - first);
            }
        }
    }
    if let Some(body) = total_word::field_mut(&mut copy, "body") {
        *body = shift(body, -first);
    }
    let since = crate::fields::mark();
    let out = numbered(&copy)?;
    crate::fields::read_rewritten(since, a, &copy);
    Ok(out)
}

/// [`trigger`] with its targets numbered from 0.
fn numbered(a: &Value) -> Result<Effect, Refusal> {
    let after = a
        .get(AFTER)
        .and_then(Value::int)
        .and_then(|i| u8::try_from(i).ok())
        .ok_or_else(|| shape("reflexive index"))?;
    let ann_orig = a.get("announcement");
    let bd_orig = a.get("body");
    // CR 603.3c, 700.2: its modes are chosen as it is put on the stack, as any trigger's.
    if let Some(body) = crate::lower::modal::trigger(a) {
        return Ok(Effect::Reflexive {
            after,
            body: Box::new(body?),
        });
    }
    // CR 601.2d, 603.12: an amount divided as the trigger is put on the stack. CR 115.1d: "any number of
    // target" objects, with no total that holds them few.
    if let (Some(ann), Some(bd)) = (ann_orig, bd_orig)
        && let Some(body) = super::m1_t5::part(ann, bd).or_else(|| reflexive_run(ann, bd, None))
    {
        return Ok(Effect::Reflexive {
            after,
            body: Box::new(body?),
        });
    }
    // CR 601.2c, 603.12: "up to <number read from the game> target ..."
    // (including carried amounts from the instruction it follows).
    let read_plan = ann_orig.and_then(reflexive_read_spread);
    let read_info = match &read_plan {
        Some((_, s, start, places)) => {
            // Read `count.UpTo` directly on `ann_orig` so the field ledger credits it (#3536).
            let expr = ann_orig
                .and_then(|a| a.get("targets")?.arr()?.get(*s))
                .and_then(|t| t.get("count")?.get("UpTo"))
                .ok_or_else(|| shape("target count"))?;
            let max = crate::lower::filter::number(expr)?;
            if let (Some(ao), Some(bo)) = (ann_orig, bd_orig)
                && let Some(res) = reflexive_run(ao, bo, Some(max.clone()))
            {
                return Ok(Effect::Reflexive {
                    after,
                    body: Box::new(res?),
                });
            }
            Some((*start, *places, max))
        }
        None => None,
    };
    let ann_in = read_plan.as_ref().map(|(c, ..)| c).or(ann_orig);
    // CR 601.2c, 603.12, 107.1c: its "up to N target", fixed multi-target,
    // per-player, totaled, and "any number of target" words spread as a mode's do
    // (`modeword::spread_mode`); a reflexive trigger never announces X (`any_only: true`).
    let spread = ann_in.zip(bd_orig).and_then(|(ann, b)| {
        crate::lower::modeword::spread_mode(ann, b, Some(total_word::MAX_TARGETS), true, true, true)
    });
    let (ann, bd) = match &spread {
        Some(ms) => (Some(&ms.ann), bd_orig.map(|_| &ms.body)),
        None => (ann_in, bd_orig),
    };
    let since = crate::fields::mark();
    let mut targets = announcement(ann)?;
    if let Some(ms) = &spread {
        total_word::mark(&mut targets, &ms.places)?;
        total_word::apply_opps(&mut targets, &ms.opps);
        total_word::apply_distinct(&mut targets, &ms.distinct, 0);
    }
    let mut body = body(bd, targets)?;
    if let Some(ms) = &spread
        && !crate::toggle::on("total-dropped")
    {
        body.totals.extend(ms.totals.iter().copied());
    }
    if let Some((start, places, max)) = read_info {
        body.read = Some(TargetRead { start, places, max });
    }
    // The spread copy lowered in the body's place: what it read is the body's (#3536).
    if let (Some(orig), Some(ms)) = (ann_orig, &spread) {
        crate::fields::read_rewritten(since, orig, &ms.ann);
    } else if let (Some(orig), Some((copy, ..))) = (ann_orig, &read_plan) {
        crate::fields::read_rewritten(since, orig, copy);
    }
    if let (Some(orig), Some(ms)) = (bd_orig, &spread) {
        crate::fields::read_rewritten(since, orig, &ms.body);
    }
    Ok(Effect::Reflexive {
        after,
        body: Box::new(body),
    })
}

/// Whether `v` holds a `ReflexiveTrigger` operation with no index.
fn refers(v: &Value) -> bool {
    match v {
        Value::Obj(m) => {
            (kind(v) == Some("ReflexiveTrigger") && args(v).get(AFTER).is_none())
                || m.iter().any(|(_, x)| refers(x))
        }
        Value::Arr(xs) => xs.iter().any(refers),
        _ => false,
    }
}

/// [`marked_list`] of a list no effect comes before.
fn mark(ins: &[Value]) -> Swap<Vec<Value>> {
    marked_list(ins, 0)
}

/// The instructions with every resolvable reflexive trigger marked, in this
/// list and in the lists an `Optional` or an `If` holds. `lead` effects (an intervening
/// "if" or a filtered event, CR 603.4) come before this list's own, so its indices are
/// raised by it; an inner list counts from its own first effect.
fn marked_list(ins: &[Value], lead: usize) -> Swap<Vec<Value>> {
    let one = super::m1p_choose::before_reflexive(ins)?;
    let one = one.or_else(|| super::m1p_look::before_reflexive(ins));
    let mut changed = one.is_some();
    let ins = one.as_deref().unwrap_or(ins);
    let mut out = ins.to_vec();
    for (j, inst) in ins.iter().enumerate() {
        let new = match kind(inst) {
            Some("Effect") => marked_effect(ins, j, lead)?,
            Some("Optional") => nested(inst, &["body"])?,
            Some("If") => nested(inst, &["then", "otherwise"])?,
            Some("ChooseOne") => options(inst)?,
            _ => None,
        };
        if let Some(new) = new {
            out[j] = new;
            changed = true;
        }
    }
    Ok(changed.then_some(out))
}

/// The choice `inst` with the list of each of its options marked (CR 608.2d).
fn options(inst: &Value) -> Swap<Value> {
    let a = args(inst);
    let Some(list) = a.get("options").and_then(Value::arr) else {
        return Ok(None);
    };
    let mut out = list.to_vec();
    let mut changed = false;
    for o in &mut out {
        if let Some(new) = mark(o.get("instructions").and_then(Value::arr).unwrap_or(&[]))? {
            *o = with(o, "instructions", Value::Arr(new));
            changed = true;
        }
    }
    Ok(changed.then(|| with(inst, "args", with(a, "options", Value::Arr(out)))))
}

/// The instruction `inst` with the lists under `keys` of its arguments marked.
fn nested(inst: &Value, keys: &[&str]) -> Swap<Value> {
    let mut a = args(inst).clone();
    let mut changed = false;
    for k in keys {
        let list = a.get(k).unwrap_or(&Value::Null);
        let Some(ins) = list.get("instructions").and_then(Value::arr) else {
            continue;
        };
        if let Some(new) = mark(ins)? {
            a = with(&a, k, with(list, "instructions", Value::Arr(new)));
            changed = true;
        }
    }
    Ok(changed.then(|| with(inst, "args", a)))
}

/// Instruction `j` of `ins` with its reflexive trigger's index set, when it is
/// one with none.
fn marked_effect(ins: &[Value], j: usize, lead: usize) -> Swap<Value> {
    let inst = &ins[j];
    let x = args(inst);
    let op = x.get("operation").unwrap_or(&Value::Null);
    if kind(op) != Some("ReflexiveTrigger") || args(op).get(AFTER).is_some() {
        return Ok(None);
    }
    // One with no members has nowhere to keep its index: each reading of the copy would ask again.
    if args(op).obj().is_none() {
        return Err(shape("reflexive index"));
    }
    let r = args(op).get("performed").and_then(Value::int);
    // CR 603.12a: "when" a condition of the resolution holds: no instruction is waited for.
    // CR 701.66b: earthbending is done once its delayed trigger is made, which no step prevents.
    if r.is_none() || r.is_some_and(|r| earthbent(ins, j, r)) {
        let op = with(op, "args", with(args(op), AFTER, Value::Int(CARRIED)));
        return Ok(Some(with(inst, "args", with(x, "operation", op))));
    }
    let i = index(ins, j, r)? + i64::try_from(lead).map_err(|_| shape("reflexive index"))?;
    let op = with(op, "args", with(args(op), AFTER, Value::Int(i)));
    // CR 608.2c, 107.1b: "that much" / "that many" in the trigger's announcement
    // or body reads what the payment, discard, sacrifice, or die roll it follows
    // performed (`Expr::Performed(CARRIED)`).
    let op = match r {
        Some(r)
            if paid(ins, j, r)
                || picked(ins, j, r)
                || rolled(ins, j, r)
                || sacrificed_any(ins, j, r)
                || moved_one(ins, j, r)
                || chosen_any(ins, j, r)
                || crate::lower::sticker::put_by(ins, j, r) =>
        {
            // CR 123.6e: "that sticker" is the one that the trigger waits for.
            let op = crate::lower::sticker::named(&op, r);
            let a = with(args(&op), "body", marked(args(&op).get("body"), r));
            let a = with(&a, "announcement", marked(args(&op).get("announcement"), r));
            with(&op, "args", a)
        }
        _ => op,
    };
    // Refused by name: its text asks a number of what entered, so it is about an entry, and a trigger that
    // an entry doesn't cause (CR 603.2, 101.2) would come all the same.
    if r.is_some_and(|r| enters(ins, j, r) && numbers(&op, r)) {
        return Err(shape("reflexive number of what entered"));
    }
    let op = r.map_or_else(|| op.clone(), |r| naming_a_target(&carrying(&op, r)));
    Ok(Some(with(inst, "args", with(x, "operation", op))))
}

/// Whether the instruction before `j` whose result is `r` puts objects onto the battlefield: a move, or a
/// look that ends with one.
fn enters(ins: &[Value], j: usize, r: i64) -> bool {
    let result = |x: &&Value| args(x).get("result").and_then(Value::int) == Some(r);
    ins.iter().take(j).find(result).is_some_and(|x| {
        let a = args(args(x).get("operation").unwrap_or(&Value::Null));
        let moved = a.get("destination").is_some_and(|d| d.get("Battlefield").is_some());
        moved || a.get("to").and_then(Value::str) == Some("Battlefield")
    })
}

/// Whether `v` reads a number of the object result `r` moved, as it is after it.
fn numbers(v: &Value, r: i64) -> bool {
    match v {
        Value::Obj(m) => {
            let of = args(v).get("object").unwrap_or(&Value::Null);
            let it = kind(v) == Some("ObjectProperty")
                && kind(of) == Some("Result")
                && of.get(EFFECT).is_none()
                && args(of).get("phase").and_then(Value::str) == Some("After")
                && args(of).get("result").and_then(Value::int) == Some(r);
            it || m.iter().any(|(_, x)| numbers(x, r))
        }
        Value::Arr(xs) => xs.iter().any(|x| numbers(x, r)),
        _ => false,
    }
}

/// The trigger `op` with each read of the objects result `r` moved or made, as they are after it, a read
/// of its own event's (CR 603.12, 608.2c).
fn carrying(op: &Value, r: i64) -> Value {
    /// The event's own word for `v`, when `v` reads those objects.
    fn it(v: &Value, r: i64) -> Option<Value> {
        let a = args(v);
        let of = |k: &str| {
            kind(v) == Some(k)
                && v.get(EFFECT).is_none()
                && a.get("phase").and_then(Value::str) == Some("After")
                && a.get("result").and_then(Value::int) == Some(r)
        };
        match () {
            () if of("Result") => Some(subject()),
            () if of("Transition") || kind(v) == Some("Created") && a.int() == Some(r) => {
                Some(total_word::node("One", subject()))
            }
            () => None,
        }
    }
    along(op, Value::Bool(true), &|v| it(v, r))
}

/// The word of a trigger's text for the object its event names.
fn subject() -> Value {
    Value::Obj(vec![("kind".into(), Value::Str("EventSubject".into()))])
}

/// The trigger `op` with each read of the one target of the text before it that it names, "that creature",
/// a read of its own event's (CR 603.12, 608.2c). Its targets are numbered on from those of that text; one
/// that names several of them is left as it is, and has no number for them.
fn naming_a_target(op: &Value) -> Value {
    fn outer(v: &Value, first: i64, seen: &mut Vec<Value>) {
        let before = |s: i64| s < first;
        match v {
            Value::Obj(m) => {
                let slot = args(v).get("slot").and_then(Value::int);
                if kind(v) == Some("Target") && slot.is_some_and(before) {
                    if !seen.contains(v) {
                        seen.push(v.clone());
                    }
                    return;
                }
                m.iter().for_each(|(_, x)| outer(x, first, seen));
            }
            Value::Arr(xs) => xs.iter().for_each(|x| outer(x, first, seen)),
            _ => {}
        }
    }
    let a = args(op);
    // The targets of a text with modes are numbered by `lower::modal`.
    let own = match raw(a, "announcement") {
        None | Some(Value::Null) => i64::MAX,
        Some(n) if raw(n, "modes").is_some_and(|m| !m.is_null()) => return op.clone(),
        Some(n) => raw(n, "targets")
            .and_then(|specs| raw(specs.arr()?.first()?, "slot")?.int())
            .unwrap_or(i64::MAX),
    };
    let mut seen = Vec::new();
    for k in ["announcement", "body"] {
        raw(a, k).into_iter().for_each(|v| outer(v, own, &mut seen));
    }
    match &seen[..] {
        [one] if a.get(CARRIES).is_none() => {
            along(op, one.clone(), &|v| (v == one).then(subject))
        }
        _ => op.clone(),
    }
}

/// The trigger `op` with each part `it` has a word for replaced by that word, and `CARRIES` set to `what`;
/// `op` itself when there is none.
fn along(op: &Value, what: Value, it: &dyn Fn(&Value) -> Option<Value>) -> Value {
    fn named(v: &Value, it: &dyn Fn(&Value) -> Option<Value>) -> Value {
        // A member that reads them is read here, where its word is taken (#3536).
        let member = |k: &str, x: &Value| match it(x) {
            Some(new) => v.get(k).map(|_| new),
            None => Some(named(x, it)),
        };
        match v {
            Value::Obj(m) => {
                Value::Obj(m.iter().filter_map(|(k, x)| Some((k.clone(), member(k, x)?))).collect())
            }
            Value::Arr(xs) => {
                let item = |x: &Value| it(x).unwrap_or_else(|| named(x, it));
                Value::Arr(xs.iter().map(item).collect())
            }
            _ => v.clone(),
        }
    }
    let a = args(op);
    let body = a.get("body").map(|b| match b.get("instructions") {
        Some(ins) => with(b, "instructions", named(ins, it)),
        None => named(b, it),
    });
    let ann = a.get("announcement").map(|n| named(n, it));
    if body.as_ref() == a.get("body") && ann.as_ref() == a.get("announcement") {
        return op.clone();
    }
    let mut a = with(a, CARRIES, what);
    for (k, v) in [("body", body), ("announcement", ann)] {
        if let Some(v) = v {
            a = with(&a, k, v);
        }
    }
    with(op, "args", a)
}

/// The effect index of the instruction before `j` whose `result` is `r`: it
/// must lower to exactly one effect, so the index names it.
fn index(ins: &[Value], j: usize, r: Option<i64>) -> Result<i64, Refusal> {
    let at = r
        .and_then(|r| {
            ins[..j].iter().position(|x| {
                kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r)
            })
        })
        .ok_or_else(|| shape("reflexive index"))?;
    // CR 608.2d: the act of a chosen set lowers together with its choice, so
    // the prefix ends before the choice, never between the two.
    let from = if chose(ins, at) { at - 1 } else { at };
    let (n, upto) = (results::start(&ins[..from])?, results::start(&ins[..=at])?);
    // A choice kept as a set of its own (`pick_set`) comes first; the act on it is waited for.
    // So does the token an amass may make, before the instruction that amasses (CR 701.47a).
    let two = from < at || amasses(&ins[at]);
    (upto == n + 1 || two && upto == n + 2)
        .then(|| i64::try_from(upto - 1).ok())
        .flatten()
        .ok_or_else(|| shape("reflexive index"))
}

/// Whether `v` is an instruction to amass.
fn amasses(v: &Value) -> bool {
    let op = args(v).get("operation").unwrap_or(&Value::Null);
    kind(op) == Some("Keyword") && args(op).get("action").is_some_and(|x| x.get("Amass").is_some())
}

/// Whether the instruction `ins[at]` acts on the set the instruction right
/// before it chose (`ChooseObjects`, then an operation on `Selected` of it).
pub(in crate::lower) fn chose(ins: &[Value], at: usize) -> bool {
    let Some(prev) = at.checked_sub(1).map(|i| &ins[i]) else {
        return false;
    };
    let result = |x: &Value| args(x).get("result").and_then(Value::int);
    let op = |x: &Value| args(x).get("operation").cloned().unwrap_or(Value::Null);
    kind(prev) == Some("Effect")
        && kind(&op(prev)) == Some("ChooseObjects")
        && result(prev).is_some_and(|c| reads_selected(&op(&ins[at]), c))
}

/// Whether `v` holds `Selected(c)`.
fn reads_selected(v: &Value, c: i64) -> bool {
    (kind(v) == Some("Selected") && args(v).int() == Some(c))
        || match v {
            Value::Obj(m) => m.iter().any(|(_, x)| reads_selected(x, c)),
            Value::Arr(xs) => xs.iter().any(|x| reads_selected(x, c)),
            _ => false,
        }
}

/// Whether the instruction before `j` whose `result` is `r` is a payment.
fn paid(ins: &[Value], j: usize, r: i64) -> bool {
    ins[..j]
        .iter()
        .find(|x| kind(x) == Some("Effect") && args(x).get("result").and_then(Value::int) == Some(r))
        .is_some_and(|x| {
            matches!(
                kind(args(x).get("operation").unwrap_or(&Value::Null)),
                Some("PayCost" | "PayAnyAmount")
            )
        })
}

/// Whether the instruction before `j` whose `result` is `r` discards the cards the one before
/// it picked (`super::picked_discard`).
fn picked(ins: &[Value], j: usize, r: i64) -> bool {
    ins[..j].iter().enumerate().any(|(at, x)| {
        kind(x) == Some("Effect")
            && args(x).get("result").and_then(Value::int) == Some(r)
            && kind(args(x).get("operation").unwrap_or(&Value::Null)) == Some("DiscardObjects")
            && chose(ins, at)
    })
}

/// Whether the instruction before `j` whose `result` is `r` rolls a die (CR 706.1a).
fn rolled(ins: &[Value], j: usize, r: i64) -> bool {
    ins[..j]
        .iter()
        .any(|x| crate::lower::dice::roll(x).is_some_and(|(.., of)| of == Some(r)))
}

/// Whether the instruction before `j` whose `result` is `r` sacrifices any number of
/// permanents (`Effect::SacrificeAny`, CR 701.21a, 603.12).
fn sacrificed_any(ins: &[Value], j: usize, r: i64) -> bool {
    ins[..j].iter().any(|x| {
        kind(x) == Some("Effect")
            && args(x).get("result").and_then(Value::int) == Some(r)
            && args(x).get("operation").is_some_and(|op| {
                kind(op) == Some("Sacrifice")
                    && args(op).get("choose").and_then(Value::str) == Some("AnyNumber")
            })
    })
}

/// Whether the instruction before `j` whose `result` is `r` sacrifices or discards: its
/// object's power, toughness or mana value goes with the trigger (CR 603.12, 608.2h). Which
/// of them move one object is the compiler's question (`routine::reflexive`).
fn moved_one(ins: &[Value], j: usize, r: i64) -> bool {
    ins[..j].iter().any(|x| {
        kind(x) == Some("Effect")
            && args(x).get("result").and_then(Value::int) == Some(r)
            && matches!(
                args(x).get("operation").and_then(kind),
                Some("Sacrifice" | "Discard")
            )
    })
}

/// Whether result `r` moves the cards chosen just before it, any number of them.
fn moved_any(ins: &[Value], j: usize, r: i64) -> bool {
    ins[..j].iter().enumerate().any(|(at, x)| {
        kind(x) == Some("Effect")
            && args(x).get("result").and_then(Value::int) == Some(r)
            && args(x).get("operation").and_then(kind) == Some("Move")
            && chose(ins, at)
    })
}

/// Whether result `r` is an earthbending (CR 701.66b).
fn earthbent(ins: &[Value], j: usize, r: i64) -> bool {
    ins[..j].iter().any(|x| {
        kind(x) == Some("Effect")
            && args(x).get("result").and_then(Value::int) == Some(r)
            && args(x)
                .get("operation")
                .filter(|op| kind(op) == Some("Keyword"))
                .is_some_and(|op| args(op).get("action").and_then(|k| k.get("Earthbend")).is_some())
    })
}

/// Whether result `r` is an act on any number of chosen objects (`m1p_choose`).
fn chosen_any(ins: &[Value], j: usize, r: i64) -> bool {
    ins[..j].iter().any(|x| {
        kind(x) == Some("Effect")
            && args(x).get("result").and_then(Value::int) == Some(r)
            && args(x).get("operation").is_some_and(super::m1p_choose::acts)
    }) || moved_any(ins, j, r)
}

/// The number `v` reads of the object result `r` moved, as it was before it, with that
/// object marked [`CARRIED`]; `None` for any other node.
fn of_the_moved(v: &Value, r: i64) -> Option<Value> {
    let (a, q) = (args(v), args(v).get("object")?);
    let t = args(q).get("objects")?;
    if kind(v) != Some("ObjectProperty")
        || kind(q) != Some("Query")
        || kind(t) != Some("Transition")
        || args(t).get("phase").and_then(Value::str) != Some("Before")
        || args(t).get("result").and_then(Value::int) != Some(r)
    {
        return None;
    }
    let t = with(t, EFFECT, Value::Int(CARRIED));
    let q = with(q, "args", with(args(q), "objects", t));
    Some(with(v, "args", with(a, "object", q)))
}

/// The number `v` reads of the objects result `r` moved, the greatest of a property, how many
/// different ones or how many pass a filter, with that set marked [`CARRIED`] (CR 603.12, 608.2h).
/// The compiler takes such a number of discarded cards alone: they are what they were in the hand,
/// so either `phase` of the set says the same.
fn of_the_set(v: &Value, r: i64) -> Option<Value> {
    let a = args(v);
    let t = args(a).get("objects").filter(|_| kind(v) == Some("CountObjects"));
    let (held, t) = match (t, kind(v)) {
        (Some(t), _) if kind(a) == Some("Matching") => (Some(a), t),
        (None, Some("Aggregate" | "CountDistinct")) => (None, a.get("objects")?),
        _ => return None,
    };
    if kind(t) != Some("Transition")
        || crate::lower::before(args(t)).is_none()
        || args(t).get("result").and_then(Value::int) != Some(r)
    {
        return None;
    }
    let t = with(t, EFFECT, Value::Int(CARRIED));
    let inner = match held {
        Some(m) => with(m, "args", with(args(m), "objects", t)),
        None => with(a, "objects", t),
    };
    Some(with(v, "args", inner))
}

/// Whether `v` is the result of the die `r` rolled, the X chosen as cost `r` was paid
/// (`BoundValue(r)`, CR 107.3f), or counts the objects result `r` moved, as
/// they were before it.
fn counts(v: &Value, r: i64) -> bool {
    let t = args(v);
    if matches!(kind(v), Some("DieResult" | "BoundValue" | crate::lower::sticker::VOWELS)) {
        return t.int() == Some(r);
    }
    let of = |t: &Value, phase: &str| {
        kind(t) == Some("Transition")
            && args(t).get("phase").and_then(Value::str) == Some(phase)
            && args(t).get("result").and_then(Value::int) == Some(r)
    };
    // CR 608.2c: the cards exiled this way are counted where they are now.
    let exiled = || {
        let f = args(t).get("filter").unwrap_or(&Value::Null);
        kind(t) == Some("Matching")
            && kind(f) == Some("InZone")
            && args(f).get("Shared").and_then(Value::str) == Some("Exile")
            && args(t).get("objects").is_some_and(|o| of(o, "After"))
    };
    kind(v) == Some("CountObjects") && (of(t, "Before") || exiled())
}

/// `v` with each `Performed` node naming result `r`, and each count of the objects it moved,
/// marked [`CARRIED`].
fn marked(v: Option<&Value>, r: i64) -> Value {
    match v {
        Some(Value::Obj(m)) => {
            let node = Value::Obj(m.clone());
            if counts(&node, r) {
                return Value::Obj(vec![
                    ("kind".into(), Value::Str("Performed".into())),
                    ("args".into(), Value::Int(r)),
                    (EFFECT.into(), Value::Int(CARRIED)),
                ]);
            }
            if let Some(new) = of_the_moved(&node, r).or_else(|| of_the_set(&node, r)) {
                return new;
            }
            let hit = kind(&node) == Some("Performed") && args(&node).int() == Some(r);
            let out = m.iter().map(|(k, x)| (k.clone(), marked(Some(x), r))).collect();
            let out = Value::Obj(out);
            if hit { with(&out, EFFECT, Value::Int(CARRIED)) } else { out }
        }
        Some(Value::Arr(xs)) => Value::Arr(xs.iter().map(|x| marked(Some(x), r)).collect()),
        Some(x) => x.clone(),
        None => Value::Null,
    }
}
