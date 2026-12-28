//! `gx-front::lower::xrun`: an "X target" object word past eight
//! places (CR 601.2c, 107.3a; design 05 "X-bounded target word past eight places").
//!
//! The last target spec of a spell or an activated ability with no modes (CR 602.2b: an
//! ability's targets are chosen as a spell's) is an object word with
//! `count: Exactly(AnnouncedX)`, no chooser, constraints or division, and every effect is one
//! `routine::word` gathers on it: lowered to one `UpTo(base, 0)` place, a `TargetCount` and
//! `ObjSet::RunWord` for each `Targets(p)`, `p` the word's slot. Each spec before it is one
//! fixed target ("target player", "target creature you control") and keeps its own place, so
//! the word's place is the last and its picks follow it (CR 115.1, 601.2c). Any other shape
//! keeps the eight-place spread.
//!
//! The effects on the word: destroy, tap, untap, skip the next untap, counters, doubling the
//! counters of each, damage to each from another place or the source, a move to another zone
//! (a shuffle into the library only of cards one player owns: the controller, or the player a
//! place before the word names), a put onto the battlefield (also attached), a phase-out or an airbend, a token
//! copy of each pick, a continuous effect, a branch of them, a choice between lists of them, and any of
//! these whose moved cards a later instruction names (`Effect::Kept`; #4344, `on_word`). Beside them
//! a body may hold any effect that names neither the word nor its place: a draw, a life change
//! (of a player another place names too), tokens, a scry, a delayed trigger, or a count of the
//! cards the word's act moved (`beside`).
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
use crate::lower::lanes::m1_t4_read::{in_event, names};
use crate::lower::total_word::{Var, variable};
use gx_ir::ability::Ability;
use gx_ir::effect::{
    Body, Destination, Effect, KeywordAct, Recipient, Target, TargetCount, TargetForm,
};
use gx_ir::filter::{Filter, ObjSet, Relation};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::Value as Num;

/// The key that marks the union standing for the run word's picks.
pub(in crate::lower) const RUN: &str = "x_run_word";

/// The count of `t`, the spec at slot `p`, when it is an object word this lane keeps as one
/// place: whether no fewer than X are chosen, and whether no more than X are (module table).
pub(in crate::lower) fn word(t: &Value, p: i64) -> Option<(bool, bool)> {
    let (min_x, max_x) = match variable(t)? {
        Var::ExactX => (true, true),
        Var::UpToX => (false, true),
        Var::Any => (false, false),
    };
    (t.get("kind").and_then(|k| k.get("Object")).is_some()
        && t.get("slot").and_then(Value::int) == Some(p))
    .then_some((min_x, max_x))
}

/// Replaces each reference to the word (slot `p`) in `v` with the run word's mark.
pub(in crate::lower) fn rewrite(v: &mut Value, p: i64) {
    if v.get("kind").and_then(Value::str) == Some("Targets")
        && v.get("args").and_then(Value::int) == Some(p)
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
        Value::Arr(a) => a.iter_mut().for_each(|x| rewrite(x, p)),
        Value::Obj(o) => o.iter_mut().for_each(|(_, x)| rewrite(x, p)),
        _ => {}
    }
}

/// Whether `e` acts on the run word with a set op `routine::word` gathers: one batch
/// over the picks (CR 608.2f). A move (CR 400.6), a put onto the battlefield (CR 110.2a),
/// a phase-out (CR 702.26a) or an airbend, a token copy of each pick (CR 707.2)
/// and a continuous effect (CR 611.2c: it affects the objects it names as it resolves)
/// are each one act per pick, as is a branch whose arms hold nothing else (CR 608.2c). A
/// shuffle into libraries takes the run word only when every pick is the controller's
/// own card or every pick one target player's (`own`): the compile step shuffles that
/// one library once (CR 701.24a). Damage from another place or the source to each pick
/// (CR 120.3) and doubling the counters of each (CR 701.10e) are one act per pick too. The
/// word's place is `p`: no other member may name it.
fn on_word(e: &Effect, own: bool, p: u8) -> bool {
    let w = |s: &ObjSet| *s == ObjSet::RunWord;
    match e {
        Effect::Destroy(s)
        | Effect::DestroyNoRegen(s)
        | Effect::Tap(s)
        | Effect::Untap(s)
        | Effect::SkipNextUntap(s)
        | Effect::CountersWhole(s, ..)
        | Effect::AddCounters { on: s, .. } => w(s),
        Effect::DamageFrom {
            source,
            to: Recipient::Objects(ObjSet::RunWord),
            amount,
        } => !names_word(&format!("{source:?} {amount:?}"), p),
        // CR 601.2d: to each pick its share of the amount divided over them.
        Effect::Damage {
            to: Recipient::Objects(ObjSet::RunWord),
            amount: Num::Share(i),
        } => *i == p,
        Effect::Move(s, d) => w(s) && (own || *d != Destination::LibraryShuffled),
        Effect::Continuous(c) => c.on == Recipient::Objects(ObjSet::RunWord),
        Effect::CreateTokenCopiesEach(k) => w(&k.of),
        // CR 608.2c, 608.2f: "for each of them, ...", the body once per pick.
        Effect::ForEachObject(x) => w(&x.set) && !names_word(&format!("{:?}", x.body), p),
        Effect::KeywordAct(a) => {
            matches!(&**a, KeywordAct::PhaseOut(s) | KeywordAct::AirbendEach(s) | KeywordAct::BecomeBlocked(s) if w(s))
        }
        Effect::Library(l) => matches!(&**l, Library::Put {
            from: Chosen::Set(s),
            to: Dest::Battlefield | Dest::BattlefieldUnderOwner | Dest::BattlefieldTurned(_),
            ..
        } if w(s)),
        Effect::If {
            cond,
            then,
            otherwise,
        } => {
            let mut arms = then.iter().chain(otherwise);
            !names_word(&format!("{cond:?}"), p)
                && !then.is_empty()
                && arms.all(|e| on_word(e, own, p))
        }
        // CR 608.2d, 105.1: "become the colour of your choice": one choice for the picks, and
        // each list of instructions acts on them.
        Effect::ChooseAmong(lists) => lists
            .iter()
            .all(|l| !l.is_empty() && l.iter().all(|e| on_word(e, own, p))),
        // CR 303.4i, 608.2f: cards put onto the battlefield attached to an object of its own place.
        Effect::PutAttached { set, host, .. } => w(set) && !names_word(&format!("{host:?}"), p),
        // CR 608.2c: what the act moved is kept for a later instruction.
        Effect::Kept(_, e) => on_word(e, own, p),
        // CR 608.2d: "you may attach them": one yes for the picks.
        Effect::May(v) => !v.is_empty() && v.iter().all(|e| on_word(e, own, p)),
        _ => false,
    }
}

/// Whether the debug text `t` of an IR member names the run word, a share of a divided
/// amount, or a target at place `p` or past it (the word's place; the run's picks have no
/// place of their own). The places before `p` are the body's other targets.
fn names_word(t: &str, p: u8) -> bool {
    let past = t.split("Target(").skip(1).any(|r| {
        let n = r.split(')').next().and_then(|n| n.parse::<u8>().ok());
        n.is_none_or(|n| n >= p)
    });
    past || t.contains("RunWord") || t.contains("Share(")
}

/// Whether `e` may stand beside the word's effects: it names neither the run word nor
/// the word's place `p` (a later instruction may read the cards the word's act moved, CR
/// 608.2c; it may name the body's other targets, CR 115.1), so it is the same act on one
/// place as on eight. A choice of objects is not taken: the compile step refuses it
/// beside a gathered word, so it keeps the spread.
fn beside(e: &Effect, p: u8) -> bool {
    let t = format!("{e:?}");
    !t.starts_with("Choose") && !names_word(&t, p)
}

/// Whether every card the word may pick has one owner the shuffle can name (CR 108.3): the
/// controller (`Owner(You)`), or the player another target at a place before `p` names
/// (`Owner(TargetPlayer(k))`), as `routine::word` reads them.
fn owned(f: &Filter, p: u8) -> bool {
    match f {
        Filter::Owner(Relation::You) => true,
        Filter::Owner(Relation::TargetPlayer(k)) => *k < p,
        Filter::AllOf(parts) => parts.iter().any(|f| owned(f, p)),
        _ => false,
    }
}

/// Whether `b`, whose word is at place `p`, acts on the run word and holds only effects
/// `routine::word` gathers on it (a top-level effect on the set, or a branch of them) or
/// effects beside them; any other body keeps the old spread.
fn supported(b: &Body, p: u8) -> bool {
    gathers(&b.effects, b.targets.get(usize::from(p)), p)
}

/// [`supported`] for `effects` alone, the word's spec `t` at place `p`: a body's, or one
/// mode's of a modal spell whose last word it is (CR 700.2c; `modeword::run_mode`).
pub(in crate::lower) fn gathers(effects: &[Effect], t: Option<&Target>, p: u8) -> bool {
    let own = t.is_some_and(|t| owned(&t.filter, p));
    effects.iter().any(|e| on_word(e, own, p))
        && effects.iter().all(|e| on_word(e, own, p) || beside(e, p))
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

/// The ability `a` whose last word divides an amount among "any number of target" objects (CR
/// 601.2d, 602.2b, 603.3d), as one place and a run word: each pick takes at least 1, so the amount, a constant,
/// the announced X or a number read from the game, is the most picks too. A constant alone in its body
/// keeps its places (`lanes::m1_t5`). `None` for any other shape.
pub(in crate::lower) fn divided(a: &Value) -> Option<Ability> {
    let since = crate::fields::mark();
    let mut out = a.clone();
    let x = inner(&mut out)?;
    let triggered = x.get("kind")?.str() == Some("Triggered");
    let ann = field_mut(field_mut(x, "args")?, "announcement")?;
    let targets = field_mut(ann, "targets")?;
    let Value::Arr(specs) = targets else {
        return None;
    };
    let alone = specs.len() == 1;
    let t = specs.last_mut()?;
    let amount = t.get("distribute").filter(|d| !d.is_null())?.clone();
    let c = t.get("count")?;
    if c.str() != Some("AnyNumber") && c.get("UpTo") != Some(&amount) {
        return None;
    }
    let total = in_event(a, || crate::lower::filter::number(&amount)).ok()?;
    // CR 601.2c, 602.2b: read as a spell is cast or an ability activated, a number names neither
    // the announced X, but as the whole of it, nor a target.
    let early = names(&amount, "AnnouncedX") || names(&amount, "Target");
    if !triggered && total != Num::X && early {
        return None;
    }
    let (count, read) = match &total {
        Num::Fixed(_) if alone => return None,
        Num::Fixed(_) => (Value::Str("AnyNumber".into()), None),
        n => {
            // CR 107.3m, 603.3d: a trigger announces no X; its X is that of its source's cast.
            let read = (triggered || *n != Num::X).then(|| n.clone());
            (Value::Obj(vec![("UpTo".into(), amount)]), read)
        }
    };
    *field_mut(t, "count")? = count;
    *field_mut(t, "distribute")? = Value::Null;
    let mut lowered = lone(&out, read)?;
    let body = body_mut(&mut lowered)?;
    let up_to = total.clone();
    let spec = body.targets.last()?.clone();
    body.divided = Some(TargetForm::Divided { spec, up_to, total });
    crate::fields::read_rewritten(since, a, &out);
    Some(lowered)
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
    // CR 115.1, 601.2c: the word is the last spec; any before it is one fixed target.
    let (t, others) = ann.get("targets")?.arr()?.split_last()?;
    let mut others = others.to_vec();
    let at = others.len();
    let p = i64::try_from(at).ok()?;
    let place = u8::try_from(at).ok()?;
    if !others.iter().enumerate().all(|(i, o)| one(o, i)) {
        return None;
    }
    let (min_x, max_x) = if read.is_some() {
        read_word(t, p)?
    } else {
        word(t, p)?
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
    others.push(spec);
    let specs = Value::Arr(others);
    for (key, v) in fields.iter_mut() {
        if key == "announcement" {
            *field_mut(v, "targets")? = specs.clone();
        } else {
            rewrite(v, p);
        }
    }
    let since = crate::fields::mark();
    let mut lowered = crate::lower::ability::ability(&out).ok()?;
    let body = body_mut(&mut lowered)?;
    let mut places = vec![None; at];
    places.push(Some(0));
    mark(&mut body.targets, &places).ok()?;
    // CR 601.2c, 107.3a: the number of picks is bounded by the announced X, read once as
    // announced; an "any number" word is bounded by nothing but its candidates (115.1d).
    body.counts.push(TargetCount {
        start: place,
        places: 1,
        min_x,
        max_x,
    });
    // CR 601.2c, 603.3d: a number read from the game bounds the picks; the engine reads
    // it once, as the targets are chosen.
    body.read = read.map(|max| gx_ir::effect::TargetRead {
        start: place,
        places: 1,
        max,
    });
    if !supported(body, place) {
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

/// Whether the fields `k` of spec `t` are all empty: no chooser, constraint or division.
fn plain(t: &Value, k: &[&str]) -> bool {
    k.iter()
        .all(|k| t.get(k).is_none_or(|v| v.is_null() || v.arr() == Some(&[])))
}

/// Whether spec `t` is one fixed target at slot `i` before the word (CR 115.1): exactly
/// one, with no chooser, constraint or division, so it keeps its own place.
pub(in crate::lower) fn one(t: &Value, i: usize) -> bool {
    let n = t.get("count").and_then(|c| c.get("Exactly"));
    n.and_then(|n| n.get("kind")).and_then(Value::str) == Some("Constant")
        && n.and_then(|n| n.get("args")).and_then(Value::int) == Some(1)
        && t.get("slot").and_then(Value::int) == i64::try_from(i).ok()
        && plain(t, &["chooser", "constraints", "distribute"])
}

/// The count flags of `t`, the spec at slot `p`, when it is an "up to N target" object word
/// whose N is read from the game (`lanes::m1_t4_read` checked N): no X bounds it either way.
fn read_word(t: &Value, p: i64) -> Option<(bool, bool)> {
    (t.get("count")?.get("UpTo").is_some()
        && t.get("kind").and_then(|k| k.get("Object")).is_some()
        && t.get("slot").and_then(Value::int) == Some(p)
        && plain(t, &["chooser", "constraints", "distribute"]))
    .then_some((false, false))
}
