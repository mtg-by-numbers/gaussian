//! `gx-front::lower::lanes::m1_t4_read`: an ability's "up to <number
//! read from the game> target ..." (CR 603.3d, 601.2c). The release gives the
//! word `count: UpTo(<expr>)` (times kicked, the event's amount, a count of
//! objects or players): the expr is lowered to a [`TargetRead`] and the word is
//! spread over the places the other targets leave of eight, as `UpTo(Constant)`
//! of that many is (`m1_t4`); the engine reads the expr as the ability's
//! targets are chosen and asks no place past it. The same for a spell and an
//! activated ability, read as it is cast or activated (CR 601.2c, 602.2b) when
//! the expr does not name the announced X. A word beside another "up to"
//! word or in a modal ability keeps its refusal. A lone word whose effects act
//! on it as a set is one place and a run word instead (`xrun::read`, #4344).
//! So is a last word "up to N target" for a constant N with a total or a comparison of its targets ([`totaled`]).
//! The X of a trigger on its source becoming monstrous is the event's amount (CR 701.37c).
//!
//! Design: [601-602 casting and activating](../../../../../docs/rules/603-triggered-abilities.md).

use super::m1_t4::{Allow, MAX_TARGETS, body_mut, field_mut, fixed_places, inner, node, raw};
use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::shape;
use gx_ir::ability::Ability;
use gx_ir::effect::TargetRead;

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

/// The count expr of spec `t` when it is `UpTo(<expr read from the game>)`:
/// neither a constant nor the announced X (a trigger announces none).
fn expr(t: &Value) -> Option<&Value> {
    let c = t.get("count")?.get("UpTo")?;
    let k = c.get("kind")?.str()?;
    (k != "Constant" && k != "AnnouncedX").then_some(c)
}

/// Whether `v` holds a node of kind `k` anywhere.
pub(in crate::lower) fn names(v: &Value, k: &str) -> bool {
    match v {
        Value::Obj(m) => {
            v.get("kind").and_then(Value::str) == Some(k) || m.iter().any(|(_, x)| names(x, k))
        }
        Value::Arr(a) => a.iter().any(|x| names(x, k)),
        _ => false,
    }
}

/// The ability `a` with its read word's count made `UpTo(Constant places)`,
/// the word's first target and its places, and the count expr.
fn word(a: &Value) -> Option<(Value, u8, u8, Value)> {
    let mut out = a.clone();
    let x = inner(&mut out)?;
    let triggered = match x.get("kind")?.str()? {
        "Triggered" => true,
        "Spell" | "Activated" => false,
        _ => return None,
    };
    let ann = field_mut(field_mut(x, "args")?, "announcement")?;
    if !ann.get("modes").is_none_or(Value::is_null) {
        return None;
    }
    let specs = ann.get("targets")?.arr()?.to_vec();
    let s = specs.iter().position(|t| expr(t).is_some())?;
    // A spell or an activated ability reads its count as it is cast or
    // activated, before any cost is paid: the announced X and the targets
    // chosen so far are not in that context, so a count that names either
    // keeps its refusal (CR 601.2b, 601.2c, 602.2b).
    if !triggered && (names(expr(&specs[s])?, "AnnouncedX") || names(expr(&specs[s])?, "Target")) {
        return None;
    }
    let allow = Allow {
        per_player: true,
        fixed: true,
        var: false,
        any_only: true,
        totals: false,
    };
    let sum = |r: core::ops::Range<usize>| r.map(|i| fixed_places(&specs, i, allow)).sum::<usize>();
    let (before, after) = (sum(0..s), sum(s + 1..specs.len()));
    let room = MAX_TARGETS.checked_sub(before + after).filter(|&r| r > 0)?;
    let max = expr(&specs[s])?.clone();
    let Value::Arr(ts) = field_mut(ann, "targets")? else {
        return None;
    };
    let count = field_mut(ts.get_mut(s)?, "count")?;
    *count = Value::Obj(vec![(
        "UpTo".into(),
        node("Constant", Value::Int(room as i64)),
    )]);
    Some((out, u8::try_from(before).ok()?, u8::try_from(room).ok()?, max))
}

/// The constant N of an "up to N target" count (CR 601.2c, 603.3d).
fn constant_cap(t: &Value) -> Option<i32> {
    let c = raw(raw(t, "count")?, "UpTo")?;
    (raw(c, "kind")?.str()? == "Constant")
        .then(|| raw(c, "args")?.int())
        .flatten()
        .and_then(|n| i32::try_from(n).ok())
}

/// The last target spec of `a`, an ability with no modes.
fn last_spec(a: &Value) -> Option<&Value> {
    let mut x = a;
    while raw(x, "kind").and_then(Value::str) == Some("WithPresentation") {
        x = raw(raw(x, "args")?, "ability")?;
    }
    if !matches!(
        raw(x, "kind").and_then(Value::str),
        Some("Spell" | "Activated" | "Triggered")
    ) {
        return None;
    }
    let ann = raw(raw(x, "args")?, "announcement")?;
    if !raw(ann, "modes").is_none_or(Value::is_null) {
        return None;
    }
    raw(ann, "targets")?.arr()?.last()
}

/// The ability `a` whose last word is "up to N target" for a constant N with a total or a comparison of its targets
/// (CR 601.2c), as one place and a run word: the run asks new targets for a set that keeps to it (CR 115.7e).
pub(in crate::lower) fn totaled(a: &Value) -> Option<Ability> {
    let t = last_spec(a)?;
    let n = constant_cap(t)?;
    raw(t, "constraints").and_then(Value::arr).filter(|c| !c.is_empty())?;
    let run = crate::lower::xrun::read(a, gx_ir::value::Value::Fixed(n))?;
    // The run keeps to this count, so it is read here (`constant_cap` only looks).
    t.get("count")?.get("UpTo").and_then(crate::lower::constant)?;
    Some(run)
}

/// `f` as the body of the triggered ability `a` reads its event (CR 603.2, 603.3d), else as is.
pub(in crate::lower) fn in_event<T>(a: &Value, f: impl FnOnce() -> T) -> T {
    let mut x = a;
    while raw(x, "kind").and_then(Value::str) == Some("WithPresentation") {
        x = raw(x, "args").and_then(|y| raw(y, "ability")).unwrap_or(&Value::Null);
    }
    let ev = raw(x, "args").and_then(|y| raw(y, "event"));
    match ev.map(crate::lower::ability::trigger_event) {
        Some(Ok(e)) => crate::lower::evsubj::body(&e, || crate::lower::dmgtrig::body(&e, f)),
        _ => f(),
    }
}

/// The count expr of the lone target spec of the triggered ability `a` when it is exactly a number read
/// from the game (CR 603.3d, 601.2c). It is lowered as a run word alone, which needs that many targets.
fn exact(a: &Value) -> Option<Value> {
    let mut x = a.clone();
    let x = inner(&mut x)?;
    let [t] = raw(raw(raw(x, "args")?, "announcement")?, "targets")?.arr()? else {
        return None;
    };
    let c = raw(raw(t, "count")?, "Exactly")?;
    (raw(x, "kind")?.str()? == "Triggered" && raw(c, "kind")?.str()? != "Constant").then(|| c.clone())
}

/// The triggered ability `a` of a permanent that becomes monstrous, its X the event's amount (CR 701.37c):
/// a trigger announces none, and refers to the X of the ability that made it monstrous.
pub(super) fn monstrous_x(a: &Value) -> Option<Value> {
    let mut out = a.clone();
    let x = inner(&mut out)?;
    let ev = raw(raw(raw(x, "args")?, "event")?, "Object")?;
    let own = raw(ev, "objects")?;
    (raw(x, "kind")?.str()? == "Triggered"
        && raw(ev, "event")?.str()? == "BecomesMonstrous"
        && raw(own, "kind")?.str()? == "SameObject"
        && raw(raw(own, "args")?, "kind")?.str()? == "Source"
        && names(x, "AnnouncedX"))
    .then(|| event_x(&mut out))?;
    Some(out)
}

/// Every announced X in `v` made the amount of the event.
fn event_x(v: &mut Value) {
    if raw(v, "kind").and_then(Value::str) == Some("AnnouncedX") {
        *v = Value::Obj(vec![("kind".into(), Value::Str("EventAmount".into()))]);
        return;
    }
    match v {
        Value::Obj(m) => m.iter_mut().for_each(|(_, x)| event_x(x)),
        Value::Arr(xs) => xs.iter_mut().for_each(event_x),
        _ => {}
    }
}

fn ability(a: &Value) -> Answer<Ability> {
    if let Some(copy) = monstrous_x(a) {
        let since = crate::fields::mark();
        let lowered = crate::lower::ability::ability(&copy);
        if lowered.is_ok() {
            crate::fields::read_rewritten(since, a, &copy);
        }
        return Some(lowered);
    }
    // Too large for the eight-place spread: lowered only as a run word.
    if let Some(n) = last_spec(a)
        .and_then(constant_cap)
        .filter(|&n| n > MAX_TARGETS as i32)
    {
        return crate::lower::xrun::read(a, gx_ir::value::Value::Fixed(n)).map(Ok);
    }
    if let Some(n) = exact(a) {
        let n = in_event(a, || crate::lower::filter::number(&n)).ok()?;
        return crate::lower::xrun::read(a, n).map(Ok);
    }
    let (spread, start, places, max) = word(a)?;
    let max = match in_event(a, || crate::lower::filter::number(&max)) {
        Ok(m) => m,
        Err(e) => return Some(Err(e)),
    };
    // #4344: a lone word whose effects act on a set is one place and a run word, its
    // number read once as the targets are chosen (`xrun::read`); else the spread.
    if let Some(ab) = crate::lower::xrun::read(a, max.clone()) {
        return Some(Ok(ab));
    }
    let lowered = super::m1_t4::ability(&spread)?;
    Some(lowered.and_then(|mut ab| {
        let body = body_mut(&mut ab).ok_or_else(|| shape("up to target"))?;
        body.read = Some(TargetRead { start, places, max });
        Ok(ab)
    }))
}
