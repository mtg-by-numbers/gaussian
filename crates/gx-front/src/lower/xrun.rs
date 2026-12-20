//! `gx-front::lower::xrun`: an "X target" object word past eight
//! places (CR 601.2c, 107.3a; design 05 "X-bounded target word past eight places").
//!
//! The one target spec of a spell or an activated ability with no modes (CR 602.2b: an
//! ability's targets are chosen as a spell's) is an object word with
//! `count: Exactly(AnnouncedX)`, no chooser, constraints or division, and every effect is one
//! `routine::word` gathers on it: lowered to one `UpTo(base, 0)` place, a `TargetCount` and
//! `ObjSet::RunWord` for each `Targets(0)`. Any other shape keeps the eight-place spread.
//!
//! The effects on the word: destroy, tap, untap, skip the next untap, counters, a move to
//! another zone and a continuous effect (#4344, `on_word`). Beside them a body may exile the
//! spell itself or make a continuous effect on other objects (`beside`).
//!
//! The same lowering takes a spell's lone "up to X target" or "any number of target"
//! object word (#4344), and an activated ability's too. A triggered ability's words keep
//! the spread until the program serves a trigger's run word ([`TRIGGERS`]). The count's
//! flags say how many picks the run holds:
//!
//! | Word | `min_x` | `max_x` | Picks (CR) |
//! |---|---|---|---|
//! | "X target" | yes | yes | exactly X (601.2c, 107.3a) |
//! | "up to X target" | no | yes | 0 to X, `DONE` ends them (601.2c) |
//! | "any number of target" | no | no | 0 or more, `DONE` ends them (115.1d, 601.2c) |
//! | "up to N target", N read from the game ([`read`]) | no | no | 0 to N, `DONE` ends them (601.2c, 603.3d) |
//!
//! A word whose number is read from the game (`lanes::m1_t4_read`) keeps that number as
//! the body's `read`, over the one place: the engine reads it once, as the spell is cast or
//! the ability is activated or put on the stack, and sizes the run by it.

use crate::json::Value;
use crate::lower::lanes::Answer;
use crate::lower::lanes::m1_t4::{self, MARK, body_mut, field_mut, inner, mark, node};
use crate::lower::total_word::{Var, variable};
use gx_ir::ability::Ability;
use gx_ir::effect::{Body, Destination, Effect, Recipient, TargetCount};
use gx_ir::filter::{ObjRef, ObjSet};

/// The key that marks the union standing for the run word's picks.
pub(in crate::lower) const RUN: &str = "x_run_word";

/// Whether a triggered ability's "any number of target" word, or its word whose number
/// is read from the game, is a run word. Not yet: the engine picks a trigger's run
/// (`gx-core::control::trigger::run`), but the real program serves `Program::run_word`
/// for spells and activated abilities only (`gx-bench::real::upto::run_word_of`), so
/// such a word keeps the spread (#4344).
const TRIGGERS: bool = false;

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

/// Whether `e` acts on the run word with a set op `routine::word` gathers: one batch
/// over the picks (CR 608.2f). A move (CR 400.6) and a continuous effect (CR 611.2c:
/// it affects the objects it names as it resolves) are each one act per pick. A
/// shuffle into libraries keeps the spread: the compile step shuffles a word's set
/// once only when every pick is the controller's own card (CR 701.24a).
fn on_word(e: &Effect) -> bool {
    match e {
        Effect::Destroy(s)
        | Effect::DestroyNoRegen(s)
        | Effect::Tap(s)
        | Effect::Untap(s)
        | Effect::SkipNextUntap(s)
        | Effect::AddCounters { on: s, .. } => *s == ObjSet::RunWord,
        Effect::Move(s, d) => *s == ObjSet::RunWord && *d != Destination::LibraryShuffled,
        Effect::Continuous(c) => c.on == Recipient::Objects(ObjSet::RunWord),
        _ => false,
    }
}

/// Whether `e` may stand beside the word's effects: it names no run word and is the
/// spell exiling itself (CR 608.2n) or a continuous effect on other objects.
fn beside(e: &Effect) -> bool {
    matches!(
        e,
        Effect::Move(ObjSet::One(ObjRef::Source), Destination::Exile) | Effect::Continuous(_)
    ) && !format!("{e:?}").contains("RunWord")
}

/// Whether `b` acts on the run word and holds only effects `routine::word` gathers on
/// it (a top-level effect on the set) or effects beside them; any other body keeps
/// the old spread.
fn supported(b: &Body) -> bool {
    b.effects.iter().any(on_word) && b.effects.iter().all(|e| on_word(e) || beside(e))
}

/// The ability `a` lowered with its variable word as one place and a run word,
/// or `None` when `a` is not that shape (it keeps the spread).
pub(in crate::lower) fn ability(a: &Value) -> Option<Ability> {
    lone(a, None)
}

/// The ability `a` lowered with its "up to N target" word, N read from the game and
/// lowered to `max`, as one place and a run word; `None` keeps the spread.
pub(in crate::lower) fn read(a: &Value, max: gx_ir::value::Value) -> Option<Ability> {
    lone(a, Some(max))
}

/// [`ability`], or with `read` [`read`].
fn lone(a: &Value, read: Option<gx_ir::value::Value>) -> Option<Ability> {
    let mut out = a.clone();
    let x = inner(&mut out)?;
    let k = x.get("kind").and_then(Value::str)?.to_owned();
    if !matches!(k.as_str(), "Spell" | "Activated" | "Triggered") {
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
    let (min_x, max_x) = if read.is_some() {
        read_word(t)?
    } else {
        word(t)?
    };
    // CR 603.3d, 107.3: a triggered ability announces no X, so its "X target" and "up to
    // X target" words keep their refusal (`m1_t4`); its other words wait for [`TRIGGERS`].
    if k == "Triggered" && (max_x || !TRIGGERS) {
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
    // CR 601.2c, 603.3d: a number read from the game bounds the picks; the engine reads
    // it once, as the targets are chosen.
    body.read = read.map(|max| gx_ir::effect::TargetRead {
        start: 0,
        places: 1,
        max,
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

/// The count flags of `t` when it is an "up to N target" object word whose N is read from
/// the game (`lanes::m1_t4_read` checked N): no X bounds it either way.
fn read_word(t: &Value) -> Option<(bool, bool)> {
    let plain = |k: &str| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[]));
    (t.get("count")?.get("UpTo").is_some()
        && t.get("kind").and_then(|k| k.get("Object")).is_some()
        && t.get("slot").and_then(Value::int) == Some(0)
        && plain("chooser")
        && plain("constraints")
        && plain("distribute"))
    .then_some((false, false))
}
