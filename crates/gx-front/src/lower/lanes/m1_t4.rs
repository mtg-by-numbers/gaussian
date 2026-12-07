//! `gx-front::lower::lanes::m1_t4`: "up to N target ..." (CR 115.1, 601.2c).
//!
//! | Release shape | IR | CR |
//! |---|---|---|
//! | a `TargetSpec` with `count: UpTo(Constant n)`, `1 <= n <= 4`, no chooser, constraints or division, in a spell, activated or triggered ability with no modes | `n` targets, each `TargetKind::UpTo(base, k)` at its place `k` in the word | 115.1, 601.2c |
//! | `Targets(s)` of that word, `n > 1` | `ObjSet::Union` of its `n` targets (one batch, `routine::members`) | 608.2c, 608.2b |
//! | `Target { slot: s, index: i }` of that word | target `start(s) + i` | 115.1 |
//! | such a word with the one constraint `DifferentFromTarget(s - 1)` ("up to two other targets"), the spec before it one plain target | its places start at 1, so the word continues target `s - 1`'s and none of its targets may be that target again | 115.3, 601.2c |
//! | the same word on a target of a mode of a modal spell | spread as above inside the mode ([`spread_mode`]); the modes' targets stay concatenated in mode order | 700.2c, 601.2c |
//!
//! The word's specs stay one per target, so every later target and every
//! reference to it moves up by `n - 1`. The engine reads the up-to mask the
//! compiled row keeps (`gx_compile::layout::upto`): an unchosen target ends
//! its word, and a later target of the word never repeats an earlier one.
//! Any other count, a body that names the word as one object while `n > 1`
//! (a damage recipient, a player set), or more than eight targets in all
//! keeps its refusal, and so does "other" on a plain target or after an
//! optional one (DONE there would end the "other" word too).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::shape;
use gx_ir::ability::Ability;
use gx_ir::effect::{Body, TargetKind};
use gx_ir::filter::{ObjRef, ObjSet};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["SelectionConstraint::DifferentFromTarget"];

/// The refusal of an "other" target this lane does not lower (module table).
const OTHER: &str = "SelectionConstraint::DifferentFromTarget";

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    set: Some(set),
    ..Hooks::NONE
};

/// The most targets of one "up to" word lowered (the engine reads up to four
/// earlier targets back, `gx_prog::filter::MAX_TARGET_REFS`).
const MAX_WORD: i64 = 4;
/// The most targets of one ability (`gx-compile` refuses more).
const MAX_TARGETS: usize = 8;
/// The key that marks a union this lane wrote, so [`set`] lowers only it.
const MARK: &str = "up_to_word";

/// The count `n` of an "up to `n` target" spec this lane lowers.
fn up_to(t: &Value) -> Option<i64> {
    let c = t.get("count")?.get("UpTo")?;
    let n = (c.get("kind")?.str()? == "Constant").then(|| c.get("args")?.int())??;
    let plain = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    ((1..=MAX_WORD).contains(&n)
        && plain("chooser")
        && (plain("constraints") || other(t).is_some())
        && plain("distribute"))
    .then_some(n)
}

/// The earlier slot `j` of an "up to N other targets" word's one constraint,
/// `DifferentFromTarget(j)` (CR 115.3: "other" excludes target `j`).
fn other(t: &Value) -> Option<i64> {
    let [c] = t.get("constraints")?.arr()? else {
        return None;
    };
    c.get("DifferentFromTarget")?.int()
}

/// The place the first target of spec `s` takes in its word: 0, or 1 for
/// "up to N other targets" (CR 601.2c), which continues the plain target just
/// before it so no target of it repeats that one. `None`: "other" this lane
/// does not lower.
fn first_place(specs: &[Value], s: usize) -> Option<u8> {
    match up_to(&specs[s]).and(other(&specs[s])) {
        None => Some(0),
        Some(j) if s > 0 && j == s as i64 - 1 && continuable(&specs[s - 1]) => Some(1),
        Some(_) => None,
    }
}

/// Sets field `k` of `c` to `v` when it has one.
fn clear(c: &mut Value, k: &str, v: Value) {
    if let Some(x) = field_mut(c, k) {
        *x = v;
    }
}

/// Whether spec `t` at slot `s` is a plain target the "other" word at slot
/// `s + 1` may continue: exactly one, required, with no constraint, so a
/// DONE on the word never ends it (CR 601.2c).
fn continuable(t: &Value) -> bool {
    let one = t
        .get("count")
        .is_some_and(|c| super::super::ability::count_one(c) == Ok(1));
    let plain = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    one && plain("chooser") && plain("constraints") && plain("distribute")
}

/// The ability's node under any presentation wrapper, mutable.
pub(super) fn inner(a: &mut Value) -> Option<&mut Value> {
    if a.get("kind").and_then(Value::str) != Some("WithPresentation") {
        return Some(a);
    }
    inner(field_mut(field_mut(a, "args")?, "ability")?)
}

pub(super) fn field_mut<'a>(v: &'a mut Value, k: &str) -> Option<&'a mut Value> {
    match v {
        Value::Obj(m) => m.iter_mut().find(|(n, _)| n == k).map(|(_, v)| v),
        _ => None,
    }
}

/// A `{"kind": k, "args": a}` node.
fn node(k: &str, a: Value) -> Value {
    Value::Obj(vec![
        ("kind".into(), Value::Str(k.into())),
        ("args".into(), a),
    ])
}

/// Where each original slot's targets start and how many it has.
pub(super) struct Map {
    pub start: Vec<i64>,
    pub count: Vec<i64>,
}

impl Map {
    fn slot(&self, s: i64) -> Option<(i64, i64)> {
        let i = usize::try_from(s).ok()?;
        Some((*self.start.get(i)?, *self.count.get(i)?))
    }
}

/// Rewrites every reference to a target in `v` (see the module table).
pub(super) fn rewrite(v: &mut Value, m: &Map) {
    let kind = v.get("kind").and_then(Value::str).map(str::to_owned);
    let arg_int = v.get("args").and_then(Value::int);
    match (kind.as_deref(), arg_int) {
        (Some("Targets"), Some(s)) => {
            if let Some((start, n)) = m.slot(s) {
                *v = if n == 1 {
                    node("Targets", Value::Int(start))
                } else {
                    let arms = (start..start + n).map(|j| node("Targets", Value::Int(j)));
                    let mut u = node("Union", Value::Arr(arms.collect()));
                    if let Value::Obj(o) = &mut u {
                        o.push((MARK.into(), Value::Bool(true)));
                    }
                    u
                };
            }
            return;
        }
        (Some("Target"), None) => {
            let a = v.get("args");
            let (s, i) = (
                a.and_then(|a| a.get("slot")?.int()),
                a.and_then(|a| a.get("index")?.int()),
            );
            if let (Some((start, n)), Some(i)) = (s.and_then(|s| m.slot(s)), i)
                && let Some(args) = field_mut(v, "args")
            {
                // An index past the word stays out of range and refuses.
                let (slot, index) = if i < n { (start + i, 0) } else { (start, i) };
                if let Some(x) = field_mut(args, "slot") {
                    *x = Value::Int(slot);
                }
                if let Some(x) = field_mut(args, "index") {
                    *x = Value::Int(index);
                }
            }
            return;
        }
        _ => {}
    }
    match v {
        Value::Arr(a) => a.iter_mut().for_each(|x| rewrite(x, m)),
        Value::Obj(o) => o.iter_mut().for_each(|(_, x)| rewrite(x, m)),
        _ => {}
    }
}

/// The target specs `specs` with each "up to" word spread one spec per
/// target, where each original slot's targets landed, and each spread
/// target's place in its word (`None` for a plain target). `None`: no "up to"
/// word, one this lane does not lower, or more than eight targets.
fn spread_specs(specs: &[Value]) -> Option<(Vec<Value>, Map, Vec<Option<u8>>)> {
    if !specs.iter().any(|t| up_to(t).is_some()) {
        return None;
    }
    let (mut map, mut spreads, mut places) = (
        Map {
            start: vec![],
            count: vec![],
        },
        vec![],
        vec![],
    );
    for (s, t) in specs.iter().enumerate() {
        if t.get("slot").and_then(Value::int) != Some(s as i64) {
            return None;
        }
        let n = up_to(t).unwrap_or(1);
        let first = first_place(specs, s)?;
        map.start.push(places.len() as i64);
        map.count.push(n);
        for p in 0..n {
            let mut c = t.clone();
            if let Some(slot) = field_mut(&mut c, "slot") {
                *slot = Value::Int(places.len() as i64);
            }
            if up_to(t).is_some() {
                clear(&mut c, "count", Value::Null);
            }
            if first == 1 {
                clear(&mut c, "constraints", Value::Arr(vec![]));
            }
            places.push(up_to(t).map(|_| first + p as u8));
            spreads.push(c);
        }
    }
    (places.len() <= MAX_TARGETS).then_some((spreads, map, places))
}

/// One mode of a modal spell (CR 700.2c) with "up to" words: its announcement
/// and body (each a mode option's member) with the words spread as for an
/// ability (module table), and each spread target's place. `None`: the mode
/// has no word this lane lowers, so the family lowers it as it is.
pub fn spread_mode(ann: &Value, body: &Value) -> Option<(Value, Value, Vec<Option<u8>>)> {
    let specs = ann.get("targets")?.arr()?;
    let (spreads, map, places) = spread_specs(specs)?;
    let (mut ann, mut body) = (ann.clone(), body.clone());
    *field_mut(&mut ann, "targets")? = Value::Arr(spreads);
    rewrite(&mut body, &map);
    Some((ann, body, places))
}

/// Marks each target of `ts` with its place in its "up to" word, as the
/// spread of [`spread_specs`] left it (`None` places stay plain).
pub fn mark(ts: &mut [gx_ir::effect::Target], places: &[Option<u8>]) -> Result<(), String> {
    if ts.len() != places.len() {
        return Err(shape("up to target"));
    }
    for (t, p) in ts.iter_mut().zip(places) {
        if let Some(p) = p {
            if !matches!(
                t.kind,
                TargetKind::Player | TargetKind::Object(_) | TargetKind::Any
            ) {
                return Err(shape("up to target"));
            }
            t.kind = TargetKind::UpTo(super::super::gift::base(t.kind), *p);
        }
    }
    Ok(())
}

/// The ability with its "up to" words spread one target each, and each
/// spread target's place in its word (`None` for a plain target).
fn spread(a: &Value) -> Option<(Value, Vec<Option<u8>>)> {
    let mut out = a.clone();
    let x = inner(&mut out)?;
    let k = x.get("kind").and_then(Value::str);
    if !matches!(k, Some("Spell" | "Activated" | "Triggered")) {
        return None;
    }
    let args = field_mut(x, "args")?;
    let ann = args.get("announcement")?;
    if !ann.get("modes").is_none_or(Value::is_null) {
        return None;
    }
    let specs = ann.get("targets")?.arr()?.to_vec();
    let (mut spreads, map, places) = spread_specs(&specs)?;
    let Value::Obj(fields) = args else {
        return None;
    };
    for (key, v) in fields.iter_mut() {
        if key == "announcement" {
            if let Some(ts) = field_mut(v, "targets") {
                *ts = Value::Arr(core::mem::take(&mut spreads));
            }
        } else {
            rewrite(v, &map);
        }
    }
    Some((out, places))
}

/// One ability with "up to" words (see the module): the shared lowering of
/// the spread ability, then each spread target marked with its place.
fn ability(a: &Value) -> Answer<Ability> {
    let Some((spread, places)) = spread(a) else {
        return names_other(a).then(|| Err(OTHER.into()));
    };
    let lowered = super::super::ability::ability(&spread);
    Some(lowered.and_then(|mut ab| {
        let body = body_mut(&mut ab).ok_or_else(|| shape("up to target"))?;
        mark(&mut body.targets, &places)?;
        Ok(ab)
    }))
}

/// Whether a target spec of `a` carries a `DifferentFromTarget` constraint
/// (any count): [`ability`] keeps that kind as the refusal.
fn names_other(a: &Value) -> bool {
    let mut x = a;
    while x.get("kind").and_then(Value::str) == Some("WithPresentation") {
        match x.get("args").and_then(|g| g.get("ability")) {
            Some(i) => x = i,
            None => return false,
        }
    }
    let specs = x
        .get("args")
        .and_then(|g| g.get("announcement")?.get("targets")?.arr());
    specs.is_some_and(|ts| {
        ts.iter().any(|t| {
            t.get("constraints")
                .and_then(Value::arr)
                .is_some_and(|cs| cs.iter().any(|c| c.get("DifferentFromTarget").is_some()))
        })
    })
}

pub(super) fn body_mut(a: &mut Ability) -> Option<&mut Body> {
    match a {
        Ability::Spell(b)
        | Ability::Activated { body: b, .. }
        | Ability::Triggered { body: b, .. } => Some(b),
        _ => None,
    }
}

/// The union this lane wrote for an "up to" word of `n > 1` targets.
fn set(v: &Value) -> Answer<ObjSet> {
    v.get(MARK)?;
    let arms = v.get("args")?.arr()?;
    let refs = arms.iter().map(|a| {
        let s = a.get("args")?.int()?;
        Some(ObjSet::One(ObjRef::Target(u8::try_from(s).ok()?)))
    });
    Some(
        refs.collect::<Option<Vec<_>>>()
            .map(ObjSet::Union)
            .ok_or_else(|| shape("up to targets")),
    )
}
