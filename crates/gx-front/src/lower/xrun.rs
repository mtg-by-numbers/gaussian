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
//! another zone (a shuffle into the library only of the controller's own cards), a put onto
//! the battlefield, a phase-out or an airbend, a token copy of each pick, a continuous effect,
//! and a branch of them (#4344, `on_word`). Beside them a body may hold any effect that names
//! neither the word nor its place: a draw, a life change, tokens, a scry, a delayed trigger,
//! or a count of the cards the word's act moved (`beside`).
//!
//! The same lowering takes a spell's lone "up to X target" or "any number of target"
//! object word (#4344), and an activated or a triggered ability's too (a trigger's picks:
//! `gx-core::control::trigger::run`). The count's flags say how many picks the run holds:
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
use gx_ir::effect::{Body, Destination, Effect, KeywordAct, Recipient, TargetCount};
use gx_ir::filter::{Filter, ObjSet, Relation};
use gx_ir::library::{Chosen, Dest, Library};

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

/// Whether `e` acts on the run word with a set op `routine::word` gathers: one batch
/// over the picks (CR 608.2f). A move (CR 400.6), a put onto the battlefield (CR 110.2a),
/// a phase-out (CR 702.26a) or an airbend, a token copy of each pick (CR 707.2)
/// and a continuous effect (CR 611.2c: it affects the objects it names as it resolves)
/// are each one act per pick, as is a branch whose arms hold nothing else (CR 608.2c). A
/// shuffle into libraries takes the run word only when every pick is the controller's
/// own card (`own`): the compile step shuffles a word's set once (CR 701.24a).
fn on_word(e: &Effect, own: bool) -> bool {
    let w = |s: &ObjSet| *s == ObjSet::RunWord;
    match e {
        Effect::Destroy(s)
        | Effect::DestroyNoRegen(s)
        | Effect::Tap(s)
        | Effect::Untap(s)
        | Effect::SkipNextUntap(s)
        | Effect::AddCounters { on: s, .. } => w(s),
        Effect::Move(s, d) => w(s) && (own || *d != Destination::LibraryShuffled),
        Effect::Continuous(c) => c.on == Recipient::Objects(ObjSet::RunWord),
        Effect::CreateTokenCopiesEach(k) => w(&k.of),
        Effect::KeywordAct(a) => {
            matches!(&**a, KeywordAct::PhaseOut(s) | KeywordAct::AirbendEach(s) if w(s))
        }
        Effect::Library(l) => matches!(&**l, Library::Put {
            from: Chosen::Set(s),
            to: Dest::Battlefield | Dest::BattlefieldUnderOwner | Dest::BattlefieldTransformed,
            ..
        } if w(s)),
        Effect::If {
            cond,
            then,
            otherwise,
        } => {
            let mut arms = then.iter().chain(otherwise);
            !format!("{cond:?}").contains("RunWord")
                && !then.is_empty()
                && arms.all(|e| on_word(e, own))
        }
        _ => false,
    }
}

/// Whether `e` may stand beside the word's effects: it names neither the run word nor
/// the word's place (a later instruction may read the cards the word's act moved, CR
/// 608.2c), so it is the same act on one place as on eight. A choice of objects is not
/// taken: the compile step refuses it beside a gathered word, so it keeps the spread.
fn beside(e: &Effect) -> bool {
    let t = format!("{e:?}");
    !t.starts_with("Choose")
        && !t.contains("RunWord")
        && !t.contains("Target(")
        && !t.contains("Share(")
}

/// Whether the word's cards are the controller's own (`Owner(You)`, as `routine::dest` reads it).
fn owned(f: &Filter) -> bool {
    match f {
        Filter::Owner(Relation::You) => true,
        Filter::AllOf(parts) => parts.iter().any(owned),
        _ => false,
    }
}

/// Whether `b` acts on the run word and holds only effects `routine::word` gathers on
/// it (a top-level effect on the set, or a branch of them) or effects beside them; any
/// other body keeps the old spread.
fn supported(b: &Body) -> bool {
    let own = b.targets.first().is_some_and(|t| owned(&t.filter));
    b.effects.iter().any(|e| on_word(e, own))
        && b.effects.iter().all(|e| on_word(e, own) || beside(e))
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
    // X target" words keep their refusal (`m1_t4`).
    if k == "Triggered" && max_x {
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
