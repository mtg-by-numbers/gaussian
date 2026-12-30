//! `gx-compile::routine::counters_on`: the number of counters of a kind on
//! one object (`Expr::CountersOn`, CR 122.1), and doubling them (CR 701.10e).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `AddCounters { on: One(o), counter: k, count: CountersOn(Some(k), o) }` | `COUNT_COUNTERS d, o, #k`, `ADD_COUNTERS o, #k, d`: as many again, counted as it resolves; an object that left has none and gets none | 701.10e |
//! | `AddCounters { on, counter: EachKind, count: CountersOn(None, o) }`, `o` the source or the event's object | `ADD_COUNTERS x, #0x400, o`: as many of each kind as `o` has, or had as it left | 122.8, 608.2h |
//! | `CountersOn(Some(k), Target(i))`, the body's lone target, read before any op that can move an object | `COUNT_COUNTERS d, ri, #k` | 122.1, 608.2b |
//! | the same of the target that deals the damage the count is of, beside other targets | as above ([`of_dealer`]) | 120.3, 608.2b |
//! | `CountersOn(Some(PlusOne), Source)` in a trigger | `ctx.event_n`, as `SubjectCountersLki(PlusOne)`: only the source's own leaves-the-battlefield row compiles it (`routine::counters_lki`) | 603.10a, 608.2h |
//!
//! A lone target the body moves is counted before its first effect
//! ([`pre_count`]): "destroy target creature; gain life equal to the +1/+1
//! counters on it" reads what it had, since a gone object has none (CR 122.2).
//!
//! `CountersOn(Some(k), Source)` is `COUNT_COUNTERS d, ctx.self, #k`: the live
//! count while the source is there and, once it left, the count its ability's
//! last-known row keeps (a `COUNTERS` entry of the LKI spill pool, CR 608.2h,
//! 122.2), whether the ability was waiting then or that departure made it.
//! Every other read (a target after a move) refuses
//! `engine:counters as it last existed`: never a wrong number. A count of every
//! kind (`CountersOn(None, o)`) is the same read with kind 0, which sums the
//! cells (CR 122.1), for the source and the lone target alike.

use super::{Compiled, Refusal, Text, counter, counter_test, each_obj, guards};

#[path = "picked_counters.rs"]
mod numbers;
#[path = "picked_counter.rs"]
mod picked;
#[path = "shared_counters.rs"]
pub(super) mod shared;
#[path = "counters_whole.rs"]
pub(super) mod whole;
use gx_ir::arith::Expr;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::value::Value;

/// The refusal of a read last-known information would have to answer.
const LKI: &str = "engine:counters as it last existed";

/// The effects of [`line`]: counters put on, taken off or moved (CR 122.1, 122.5).
pub(super) fn takes(e: &Effect) -> bool {
    matches!(
        e,
        Effect::AddCounters { .. }
            | Effect::RemoveCounters(..)
            | Effect::MoveCounters { .. }
            | Effect::CountersWhole(..)
            | Effect::SpellEntersWith(..)
            | Effect::PickedCounter(..)
            | Effect::PickedCounters(..)
            | Effect::SharedCounters(..)
            | Effect::PutPlayerCounters { .. }
            | Effect::LosePlayerCounters(..)
    )
}

/// What `COLLECT_NEXT` collects of a put of counters (`gx_state::event::emit::COLLECT_COUNTERED`).
pub(super) const COLLECTED: u16 = 0x10;

/// The counters instruction `e`; a put leaves what counters were put on for a later instruction.
pub(super) fn step(
    e: &Effect,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match e {
        Effect::AddCounters { .. } => {
            super::results::acting(COLLECTED, c, t, |c, t| line(e, alone, c, t))
        }
        _ => line(e, alone, c, t),
    }
}

/// `AddCounters`: a doubling of one kind on one object (CR 701.10e), else
/// [`counter::add_counters`].
/// An `AddCounters` or a `RemoveCounters` line (CR 122.1, 122.8).
pub(super) fn line(
    e: &Effect,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match e {
        Effect::AddCounters { on, counter, count } => {
            on_the_pick(on, t, |t| add_counters(on, *counter, count, alone, c, t))?;
            // The pick made for this put alone (CR 608.2d): forgotten, so
            // the body's later picks are numbered as if it had not been.
            if *on == ObjSet::One(ObjRef::Picked(u8::MAX)) {
                t.picked.pop();
            }
            Ok(())
        }
        Effect::RemoveCounters(on, counter, count) => on_the_pick(on, t, |t| {
            counter::remove_counters(on, *counter, count, alone, c, t)
        }),
        Effect::MoveCounters {
            from,
            to,
            counter,
            count,
        } => counter::move_counters(*from, *to, *counter, count.as_ref(), c, t),
        Effect::SpellEntersWith(o, counter, n) => spell_enters_with(*o, *counter, n, c, t),
        Effect::CountersWhole(on, counter, remove) => {
            whole::line(on, *counter, *remove, alone, c, t)
        }
        Effect::PickedCounter(x) => picked::line(x, c, t),
        Effect::PickedCounters(x) => numbers::line(x, c, t),
        Effect::SharedCounters(x) => shared::line(x, c, t),
        Effect::PutPlayerCounters {
            players,
            counter,
            count,
        } => counter::add_player_counters(players, *counter, count, alone, c, t),
        Effect::LosePlayerCounters(players, k) => {
            counter::lose_player_counters(players, *k, alone, t)
        }
        _ => Err("compile:not a counters line".into()),
    }
}

/// `put`, a step on `on` that reads it first, jumped over when `on` is a pick that found none.
fn on_the_pick(
    on: &ObjSet,
    t: &mut Text<'_>,
    put: impl FnOnce(&mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    match on {
        ObjSet::One(ObjRef::Picked(k)) => super::if_there(&t.picked_operand(*k)?, t, put),
        _ => put(t),
    }
}

fn add_counters(
    on: &ObjSet,
    k: Counter,
    count: &Value,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Value::Expr(e) = count else {
        return counter::add_counters(on, k, count, alone, c, t);
    };
    if let (Counter::EachKind, Expr::CountersOn(None, from)) = (k, &**e) {
        return its_counters(on, *from, alone, c, t);
    }
    let ObjSet::One(o) = on else {
        return counter::add_counters(on, k, count, alone, c, t);
    };
    if **e != Expr::CountersOn(Some(k), *o) {
        return counter::add_counters(on, k, count, alone, c, t);
    }
    let id = counter::of(k, t.st)?;
    let src = guards::resolve_obj(*o, t)?;
    let d = t.reg()?;
    t.lines.push(format!("COUNT_COUNTERS r{d}, {src}, #{id}"));
    // Mutant: one counter more, not as many again.
    let n = if crate::toggle::on("counters-doubled-by-one") {
        "#1".to_string()
    } else {
        format!("r{d}")
    };
    each_obj(on, alone, false, t, c, |x| {
        format!("ADD_COUNTERS {x}, #{id}, {n}")
    })
}

/// `ADD_COUNTERS` counter operand (`gx-core::exec::KINDS_OF_COUNTER`): the count names an object.
const KINDS_OF: u16 = 0x400;

/// "Put its counters on": on each object of `on` as many counters of each kind as `from` has, or
/// had as it left (CR 122.8, 608.2h). `from` is the ability's source or the event's object, whose
/// last-known rows keep them; the engine reads no other object that may have left.
fn its_counters(
    on: &ObjSet,
    from: ObjRef,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let put = |from: &str, x: &str| format!("ADD_COUNTERS {x}, #{KINDS_OF}, {from}");
    match from {
        ObjRef::Source => each_obj(on, alone, false, t, c, |x| put("ctx.self", x)),
        ObjRef::EventSubject => super::evmember::each(c, t, |c, t, member| {
            each_obj(on, false, false, t, c, |x| put(member, x))
        }),
        _ => Err(LKI.into()),
    }
}

/// What the prologue read of a moved target before its first effect: the
/// counts ([`pre_count`]) and the history tests ([`pre_test`]).
#[derive(Default)]
pub(crate) struct PreReads {
    /// `(kind, target, register)`.
    pub(super) counts: Vec<(Option<Counter>, u8, u8)>,
    /// `(target, filter, register)`.
    pub(super) tests: Vec<(u8, gx_ir::filter::Filter, u8)>,
}

/// The register holding the answer of `Is(o, f)` that the prologue already
/// read ([`pre_test`]), or else the source's counters (`counter_test`).
pub(super) fn answered(
    o: ObjRef,
    f: &gx_ir::filter::Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<String>, Refusal> {
    if let ObjRef::Target(i) = o
        && let Some(r) = pre_tested(i, f, t)
    {
        return Ok(Some(r));
    }
    if o == ObjRef::SourceBecame {
        return super::follow::became_is(f, c, t).map(Some);
    }
    super::counter_test::source_read(o, f, t)
}

/// The counts of a moved lone target (CR 122.1, 608.2h, 122.2): a target the
/// body moves has no counters once it left, so each `CountersOn` of it is
/// counted by `COUNT_COUNTERS` before the first effect (the target is legal
/// there, CR 608.2b) and the read after the move is that register. A target
/// the body never moves is counted where it is read.
pub(super) fn pre_count(t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.targets.len() != 1 || t.asof.moved() & 1 == 0 {
        return Ok(());
    }
    for (k, i) in t.asof.counted().to_vec() {
        if i != 0 {
            continue;
        }
        let id = match k {
            None => 0,
            // Mutant: the other kind of the `±1/±1` pair is counted.
            Some(Counter::PlusOne) if crate::toggle::on("counters-on-reads-other-kind") => {
                counter::of(Counter::MinusOne, t.st)?
            }
            Some(k) => counter::of(k, t.st)?,
        };
        let d = t.reg()?;
        t.lines.push(format!("COUNT_COUNTERS r{d}, r{i}, #{id}"));
        t.pre_counts.counts.push((k, i, d));
    }
    Ok(())
}

/// The this-turn history tests of a moved target (CR 120.3, 608.2h, 400.7):
/// "exile target creature; if it was dealt damage this turn, ..." reads a
/// fact the move clears and last known information does not keep, so each
/// such `TEST` of a target the body moves runs before its first effect (the
/// target is legal there, CR 608.2b), and the condition reads that register.
pub(super) fn pre_test(
    b: &gx_ir::effect::Body,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let moved = t.asof.moved();
    for (i, f) in super::targets::history::tests(b) {
        if moved & (1 << i) == 0 || usize::from(i) >= t.targets.len() {
            continue;
        }
        if crate::toggle::on("history-test-after-move") {
            continue;
        }
        let fr = super::filter_ref(c, &f, t)?;
        let d = t.reg()?;
        t.lines.push(format!("TEST r{d}, {fr}, r{i}"));
        t.pre_counts.tests.push((i, f, d));
    }
    Ok(())
}

/// The register [`pre_test`] tested `f` of target `i` into, if it did.
pub(super) fn pre_tested(i: u8, f: &gx_ir::filter::Filter, t: &Text<'_>) -> Option<String> {
    t.pre_counts
        .tests
        .iter()
        .find(|(j, g, _)| *j == i && g == f)
        .map(|&(_, _, d)| format!("r{d}"))
}

/// The register [`pre_count`] counted `k` of target `i` into, if it did.
fn pre_counted(k: Option<Counter>, i: u8, t: &Text<'_>) -> Option<String> {
    t.pre_counts
        .counts
        .iter()
        .find(|&&(kk, ii, _)| kk == k && ii == i)
        .map(|&(_, _, d)| format!("r{d}"))
}

/// `CountersOn(None, o)`: the counters of every kind on `o` (CR 122.1) as one
/// `COUNT_COUNTERS` of kind 0. The source reads live, or from its ability's
/// last-known row once it left (CR 608.2h, 122.2); the body's lone target
/// reads before any op that can move it (CR 608.2b); any other read refuses.
fn all_kinds(o: ObjRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    if let ObjRef::Target(i) = o
        && let Some(r) = pre_counted(None, i, t)
    {
        return Ok(r);
    }
    let from = match o {
        ObjRef::Target(i)
            if t.targets.len() == 1 && !t.lines.iter().any(|l| counter_test::moves(l)) =>
        {
            format!("r{i}")
        }
        ObjRef::Source => "ctx.self".to_string(),
        _ => return Err(LKI.into()),
    };
    let d = t.reg()?;
    t.lines.push(format!("COUNT_COUNTERS r{d}, {from}, #0"));
    Ok(format!("r{d}"))
}

/// The counters `n` counts on target `s`, when that target deals the damage and no op can have
/// moved it: were it gone it would deal none, whatever it had (CR 608.2b, 120.3).
pub(super) fn of_dealer(n: &Value, s: u8, t: &mut Text<'_>) -> Result<Option<String>, Refusal> {
    let Value::Expr(e) = n else {
        return Ok(None);
    };
    match &**e {
        Expr::CountersOn(Some(k), ObjRef::Target(i))
            if *i == s && !t.lines.iter().any(|l| counter_test::moves(l)) =>
        {
            let (id, d) = (counter::of(*k, t.st)?, t.reg()?);
            t.lines.push(format!("COUNT_COUNTERS r{d}, r{s}, #{id}"));
            Ok(Some(format!("r{d}")))
        }
        _ => Ok(None),
    }
}

/// `Expr::CountersOn(k, o)` as an operand.
pub(super) fn read(
    k: Option<Counter>,
    o: ObjRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    // CR 122.1: no kind is every kind, `COUNT_COUNTERS` with kind 0: the
    // total of the cells the object holds. Only the source (live, or the
    // last-known row its ability holds) and the lone target before a move
    // read it; any other object refuses as the one-kind read does.
    let Some(k) = k else {
        return all_kinds(o, t);
    };
    if let ObjRef::Target(i) = o
        && let Some(r) = pre_counted(Some(k), i, t)
    {
        return Ok(r);
    }
    match o {
        // CR 608.2b: a lone target that is illegal stops the whole body, so
        // a legal one is on the battlefield until an op moves it.
        ObjRef::Target(i)
            if t.targets.len() == 1 && !t.lines.iter().any(|l| counter_test::moves(l)) =>
        {
            // Mutant: the other kind of the `±1/±1` pair is counted.
            let k = match k {
                Counter::PlusOne if crate::toggle::on("counters-on-reads-other-kind") => {
                    Counter::MinusOne
                }
                k => k,
            };
            let id = counter::of(k, t.st)?;
            let d = t.reg()?;
            t.lines.push(format!("COUNT_COUNTERS r{d}, r{i}, #{id}"));
            Ok(format!("r{d}"))
        }
        // CR 603.10a: the +1/+1 counters the source had as its own leave
        // occurred, carried in the pending row's amount. Non-departure triggers
        // (`follow::source_live`) fall through to `COUNT_COUNTERS` on `ctx.self`.
        ObjRef::Source if k == Counter::PlusOne && t.trigger && !super::follow::source_live() => {
            c.reads_counters_lki = true;
            Ok("ctx.event_n".into())
        }
        // CR 608.2h, 122.2: the source's count of kind `k`, live while it is
        // on the battlefield and, once it left, the count its ability's
        // last-known row holds (`COUNT_COUNTERS` reads either).
        ObjRef::Source => {
            if t.trigger
                && k == Counter::PlusOne
                && crate::toggle::on("trigger-source-counters-zero")
            {
                return Ok("#0".into());
            }
            let id = counter::of(k, t.st)?;
            let d = t.reg()?;
            t.lines
                .push(format!("COUNT_COUNTERS r{d}, ctx.self, #{id}"));
            Ok(format!("r{d}"))
        }
        _ => Err(LKI.into()),
    }
}

/// `Effect::SpellEntersWith`: `DESIGNATE spell, code, n` by the kind's row of
/// [`gx_prog::enter::ENTERS_WITH`] (CR 614.1c); a kind without a row refuses by name.
fn spell_enters_with(
    o: ObjRef,
    counter: Counter,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    use gx_prog::enter::ENTERS_WITH;
    let id = counter::of(counter, t.st)?;
    const UNDER: usize = ENTERS_WITH.len() - 1;
    let Some(k) = ENTERS_WITH.iter().find(|k| k.counter == id) else {
        return Err("engine:counter a spell enters with".into());
    };
    let (k, n) = match crate::enter::under(n)? {
        // The condition is asked as it enters (CR 614.12), so it goes along.
        Some(v) if id == ENTERS_WITH[UNDER].counter => (&ENTERS_WITH[UNDER], format!("#{v}")),
        Some(_) => return Err("engine:counter a spell enters with".into()),
        None => (k, super::value::amount(n, c, t)?),
    };
    if o == ObjRef::EventSubject {
        return super::evmember::each(c, t, |_, t, m| {
            t.lines.push(format!("DESIGNATE {m}, #{}, {n}", k.code));
            Ok(())
        });
    }
    let o = super::resolve_obj(o, t)?;
    t.lines.push(format!("DESIGNATE {o}, #{}, {n}", k.code));
    Ok(())
}
