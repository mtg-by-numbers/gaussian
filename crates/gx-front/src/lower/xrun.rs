//! `gx-front::lower::xrun`: an "X target" object word past eight
//! places (CR 601.2c, 107.3a; design 05 "X-bounded target word past eight places").
//!
//! The one target spec of a spell or an activated ability with no modes (CR 602.2b: an
//! ability's targets are chosen as a spell's) is an object word with
//! `count: Exactly(AnnouncedX)`, no chooser, constraints or division, and every effect is one
//! `routine::word` gathers on it: lowered to one `UpTo(base, 0)` place, a `TargetCount` and
//! `ObjSet::RunWord` for each `Targets(0)`. Any other shape keeps the eight-place spread.
//!
//! The same lowering takes a spell's lone "up to X target" or "any number of target"
//! object word (#4344); an activated ability's keeps the spread until its pick loop
//! reads an open run. The count's flags say how many picks the run holds:
//!
//! | Word | `min_x` | `max_x` | Picks (CR) |
//! |---|---|---|---|
//! | "X target" | yes | yes | exactly X (601.2c, 107.3a) |
//! | "up to X target" | no | yes | 0 to X, `DONE` ends them (601.2c) |
//! | "any number of target" | no | no | 0 or more, `DONE` ends them (115.1d, 601.2c) |

use crate::json::Value;
use crate::lower::lanes::Answer;
use crate::lower::lanes::m1_t4::{self, MARK, body_mut, field_mut, inner, mark, node};
use crate::lower::total_word::{Var, variable};
use gx_ir::ability::Ability;
use gx_ir::effect::{Body, Effect, TargetCount};
use gx_ir::filter::ObjSet;

/// The key that marks the union standing for the run word's picks.
pub(in crate::lower) const RUN: &str = "x_run_word";

/// The count of `t` when it is an object word this lane keeps as one place: whether
/// no fewer than X are chosen, and whether no more than X are (module table).
fn word(t: &Value) -> Option<(bool, bool)> {
    let (min_x, max_x) = match variable(t)? {
        Var::ExactX => (true, true),
        Var::UpToX => (false, true),
        Var::Any => (false, false),
    };
    (t.get("kind").and_then(|k| k.get("Object")).is_some()
        && t.get("slot").and_then(Value::int) == Some(0))
    .then_some((min_x, max_x))
}

/// Replaces each reference to the word (slot 0) in `v` with the run word's mark.
fn rewrite(v: &mut Value) {
    if v.get("kind").and_then(Value::str) == Some("Targets")
        && v.get("args").and_then(Value::int) == Some(0)
    {
        let mut u = node("Union", Value::Arr(vec![node("Targets", Value::Int(0))]));
        if let Value::Obj(o) = &mut u {
            o.push((MARK.into(), Value::Bool(true)));
            o.push((RUN.into(), Value::Bool(true)));
        }
        *v = u;
        return;
    }
    match v {
        Value::Arr(a) => a.iter_mut().for_each(rewrite),
        Value::Obj(o) => o.iter_mut().for_each(|(_, x)| rewrite(x)),
        _ => {}
    }
}

/// Whether `b` is only effects `routine::word` gathers on the run word (a
/// top-level effect on the set); any other body keeps the old spread.
fn supported(b: &Body) -> bool {
    !b.effects.is_empty()
        && b.effects.iter().all(|e| {
            matches!(
                e,
                Effect::Destroy(ObjSet::RunWord)
                    | Effect::DestroyNoRegen(ObjSet::RunWord)
                    | Effect::Tap(ObjSet::RunWord)
                    | Effect::Untap(ObjSet::RunWord)
                    | Effect::SkipNextUntap(ObjSet::RunWord)
                    | Effect::AddCounters {
                        on: ObjSet::RunWord,
                        ..
                    }
            )
        })
}

/// The ability `a` lowered with its variable word as one place and a run word,
/// or `None` when `a` is not that shape (it keeps the spread).
pub(in crate::lower) fn ability(a: &Value) -> Option<Ability> {
    let mut out = a.clone();
    let x = inner(&mut out)?;
    let k = x.get("kind").and_then(Value::str)?.to_owned();
    if !matches!(k.as_str(), "Spell" | "Activated") {
        return None;
    }
    let args = field_mut(x, "args")?;
    let ann = args.get("announcement")?;
    if !ann.get("modes").is_none_or(Value::is_null) {
        return None;
    }
    let [t] = ann.get("targets")?.arr()? else {
        return None;
    };
    let (min_x, max_x) = word(t)?;
    // An open word only on a spell: `cast::run` sizes and ends its picks (CR 601.2c).
    if !(min_x && max_x) && k != "Spell" {
        return None;
    }
    let mut spec = t.clone();
    *field_mut(&mut spec, "count")? = Value::Null;
    let Value::Obj(fields) = args else {
        return None;
    };
    for (key, v) in fields.iter_mut() {
        if key == "announcement" {
            *field_mut(v, "targets")? = Value::Arr(vec![spec.clone()]);
        } else {
            rewrite(v);
        }
    }
    let since = crate::fields::mark();
    let mut lowered = crate::lower::ability::ability(&out).ok()?;
    let body = body_mut(&mut lowered)?;
    mark(&mut body.targets, &[Some(0)]).ok()?;
    // CR 601.2c, 107.3a: the number of picks is bounded by the announced X, read once as
    // announced; an "any number" word is bounded by nothing but its candidates (115.1d).
    body.counts.push(TargetCount {
        start: 0,
        places: 1,
        min_x,
        max_x,
    });
    if !supported(body) {
        return None;
    }
    // #3536: the rewritten copy lowered in `a`'s place, so the members the rewrite
    // changed (the word's count, each reference to it in the body) were read.
    crate::fields::read_rewritten(since, a, &out);
    Some(lowered)
}

/// The lane's `ability` hook: the run word's shape, else the spread of `m1_t4`.
pub(in crate::lower) fn hook(a: &Value) -> Answer<Ability> {
    ability(a).map(Ok).or_else(|| m1_t4::ability(a))
}

/// The lane's `set` hook: the run word's mark, else the union of `m1_t4`.
pub(in crate::lower) fn set(v: &Value) -> Answer<ObjSet> {
    if v.get(MARK).is_some() && v.get(RUN).is_some() {
        return Some(Ok(ObjSet::RunWord));
    }
    m1_t4::set(v)
}
