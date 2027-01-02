//! `gx-compile::routine::m1p_castcond`: the numbers a spell's own routine counts for the records of
//! its cost (CR 601.2f, 118.9, 601.3d): `casting::Rows::numbers`, served as `Program::cast_extra`.
//!
//! A record that counts only while a condition holds has a number too, 1 while it holds and 0 while
//! it does not. The ops that count stand behind the routine's end (`value::numbers`): the engine runs
//! them alone, for the caster, as the spell is listed or begun and as its total cost is determined, and
//! none of them runs as the spell resolves. Before the cast the card may still be where it is cast from, so a
//! count of a zone off the battlefield leaves the card itself out (CR 601.2a). A number or a condition
//! that asks for more than the players and the objects of a zone refuses ([`apart`], [`cond_apart`]),
//! and so does a filter that reads what is not there before the cast ([`fills::NUMBER`]).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#total-cost-6012f); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::casting::{Rows, pips_of};
use crate::filter::{Refusal, Site, Subtypes, compile_with, fills};
use gx_ir::arith::{Expr, WatchEdge};
use gx_ir::casting::Casting;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::{Cond, Measure};
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::{self as prog, flag};
use gx_prog::spell::{Cond as Row, GENERIC};

/// Appends the record of `If(k, rule)` and its condition to `rows`.
pub(crate) fn row(k: &Cond, rule: &Casting, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let has = |f: fn(&prog::Casting) -> bool| rows.records.iter().any(f);
    let record = match rule {
        Casting::ReduceSelf(pips) => prog::Casting {
            flags: flag::REDUCE | flag::VALUE,
            pips: pips_of(pips)?,
            ..Default::default()
        },
        // CR 118.9a: one alternative cost; the stage pays one leg a cast.
        Casting::AlternativeCost(_) if has(|r| r.alternative() || r.alt.kind != 0) => {
            return Err("engine:alternative cost".into());
        }
        Casting::AlternativeCost(c) => crate::casting::alternative(c, st)?,
        // Flash while the condition holds: the flash-for record with no surcharge.
        Casting::FlashFor(m) if m.is_empty() && !has(prog::Casting::flash_for) => prog::Casting {
            flags: flag::FLASH_FOR,
            ..Default::default()
        },
        _ => return Err("engine:conditional cast cost rule".into()),
    };
    let why = "engine:conditional cast cost condition".into();
    push(record, &while_holds(k), st, rows, why)
}

/// Appends undaunted's reduction by `m` for each opponent still in the game (CR 702.125a) to `rows`.
pub(crate) fn per_opponent(
    m: &gx_ir::casting::Pips,
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let record = prog::Casting {
        flags: flag::REDUCE | flag::VALUE,
        pips: pips_of(m)?,
        ..Default::default()
    };
    let n = Value::Expr(Box::new(Expr::Players(PlayerSet::Opponents(
        PlayerRef::You,
    ))));
    push(record, &n, st, rows, "engine:value reduction".into())
}

/// Appends "cast this only if `k`" to `rows` (CR 601.3): a record that says nothing itself
/// (`prog::Casting::only_if`), the condition beside it. A face has one.
pub(crate) fn only_if(k: &Cond, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let why = "engine:cast restriction condition".into();
    push(prog::Casting::NONE, &while_holds(k), st, rows, why)
}

/// Appends `record`, an optional cost or one that says nothing, and the condition `k` whose answer is noted beside it as the spell
/// becomes cast (CR 601.2i): it has nothing to say about whether the cost may be paid.
pub(crate) fn noted(
    record: prog::Casting,
    k: &Cond,
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let why = "engine:condition noted as cast".into();
    // The note is the second of the bits that say which optional costs were paid.
    if rows.records.iter().any(prog::Casting::is_kick) {
        return Err(why);
    }
    push(record, &while_holds(k), st, rows, why)
}

/// Appends the permission `record` to cast the card from its owner's graveyard, or from exile, held
/// while `k` does (CR 601.3, 113.6). It is asked where the card still lies, so a condition that would
/// count the card itself refuses: the number leaves the card out ([`cond_apart`]).
pub(crate) fn yard(
    record: prog::Casting,
    k: &Cond,
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let why = "engine:graveyard cast condition".into();
    if cond_apart(k, st).as_ref() != Some(k) {
        return Err(why);
    }
    push(record, &while_holds(k), st, rows, why)
}

/// Appends the record of a reduction by `v`, a number no packed count holds: one `{1}` for each.
/// `why`, the packed counts' refusal, for a number not read this way.
pub(crate) fn amount(
    v: &Value,
    st: &Subtypes,
    rows: &mut Rows,
    why: Refusal,
) -> Result<(), Refusal> {
    let mut record = prog::Casting {
        flags: flag::REDUCE | flag::VALUE,
        ..Default::default()
    };
    record.pips[GENERIC] = 1;
    push(record, v, st, rows, why)
}

/// The number that is 1 while `k` holds, else 0.
fn while_holds(k: &Cond) -> Value {
    Value::When(Box::new(k.clone()), Box::new(Value::Fixed(1)))
}

/// Appends `record` and the number counted for it to `rows`; `why` for a number not read this way.
/// No reader could tell two equal records apart: two reductions by the same mana are one by the sum of
/// their numbers (CR 601.2f), and any other second one refuses.
fn push(
    record: prog::Casting,
    v: &Value,
    st: &Subtypes,
    rows: &mut Rows,
    why: Refusal,
) -> Result<(), Refusal> {
    let Some(v) = apart(v, st) else {
        return Err(why);
    };
    if let Some(twin) = rows.records.iter().position(|r| *r == record) {
        let mut numbers = rows.numbers.iter_mut();
        let own = numbers.find(|n| usize::from(n.0) == twin);
        let Some((_, n)) = own.filter(|_| record.reduces()) else {
            return Err(why);
        };
        *n = Value::Expr(Box::new(Expr::Add(n.clone(), v)));
        return Ok(());
    }
    let at = u8::try_from(rows.records.len())
        .ok()
        .filter(|&n| usize::from(n) < prog::MAX_PER_FACE)
        .ok_or("engine:casting records")?;
    rows.records.push(record);
    rows.numbers.push((at, v));
    Ok(())
}

/// `v` with the card itself left out of each count of a zone off the battlefield (CR 601.2a: it is on
/// the stack as the cost is determined), or `None` for a number that reads anything but players and
/// the objects of a zone: the spell, its X, a target or an event is not there before the cast.
fn apart(v: &Value, st: &Subtypes) -> Option<Value> {
    let two = |a: &Value, b: &Value| Some((apart(a, st)?, apart(b, st)?));
    Some(match v {
        Value::Fixed(_) => v.clone(),
        Value::Count(s) => Value::Count(Box::new(set_apart(s, st)?)),
        Value::When(k, v) => Value::When(Box::new(cond_apart(k, st)?), Box::new(apart(v, st)?)),
        Value::Expr(e) => Value::Expr(Box::new(match &**e {
            Expr::Sum(p, s) => Expr::Sum(*p, set_apart(s, st)?),
            Expr::Most(p, s) => Expr::Most(*p, set_apart(s, st)?),
            Expr::Least(p, s) => Expr::Least(*p, set_apart(s, st)?),
            Expr::CountersIn(k, s) => Expr::CountersIn(*k, set_apart(s, st)?),
            Expr::DoorsOf(s) => Expr::DoorsOf(set_apart(s, st)?),
            Expr::Distinct(s, p) => Expr::Distinct(set_apart(s, st)?, *p),
            Expr::LargestGroup(s, p) => Expr::LargestGroup(set_apart(s, st)?, *p),
            Expr::Add(a, b) => two(a, b).map(|(a, b)| Expr::Add(a, b))?,
            Expr::Sub(a, b) => two(a, b).map(|(a, b)| Expr::Sub(a, b))?,
            Expr::Mul(a, b) => two(a, b).map(|(a, b)| Expr::Mul(a, b))?,
            Expr::Max(a, b) => two(a, b).map(|(a, b)| Expr::Max(a, b))?,
            Expr::Min(a, b) => two(a, b).map(|(a, b)| Expr::Min(a, b))?,
            Expr::Div(a, b, r) => two(a, b).map(|(a, b)| Expr::Div(a, b, *r))?,
            // CR 601.2i: a card still to be cast is no spell cast this turn, so each one is another.
            Expr::Watched {
                edge: WatchEdge::Cast,
                filter,
            } => super::history::but_source(filter)
                .map_or_else(|| (**e).clone(), super::history::casts_of),
            // CR 500.1: what earlier turns came to, a player's own rows as those of this turn are.
            Expr::Earlier(turns, of) => match apart(&Value::Expr(of.clone()), st)? {
                Value::Expr(of) => Expr::Earlier(*turns, of),
                _ => return None,
            },
            Expr::Watched { .. }
            | Expr::WatchedBy { .. }
            | Expr::TurnHistory(..)
            | Expr::Players(_)
            | Expr::Life(_)
            | Expr::StartingLife(_)
            | Expr::AmongPlayers(_, Measure::Life, _) => (**e).clone(),
            Expr::AmongPlayers(all, Measure::Count(f), x) => {
                Expr::AmongPlayers(*all, Measure::Count(others(f, st)?), *x)
            }
            _ => return None,
        })),
        _ => return None,
    })
}

/// [`apart`] for a condition.
fn cond_apart(k: &Cond, st: &Subtypes) -> Option<Cond> {
    let each = |v: &[Cond]| {
        v.iter()
            .map(|k| cond_apart(k, st))
            .collect::<Option<Vec<_>>>()
    };
    Some(match k {
        // "Zero or more" always holds: a lowering that lost its number.
        Cond::Compare(_, Cmp::Ge, Value::Fixed(0)) => return None,
        Cond::Compare(a, op, b) => Cond::Compare(apart(a, st)?, *op, apart(b, st)?),
        Cond::Not(x) => Cond::Not(Box::new(cond_apart(x, st)?)),
        Cond::All(v) => Cond::All(each(v)?),
        Cond::Any(v) => Cond::Any(each(v)?),
        Cond::SomePlayer(w) => {
            let mut w = w.clone();
            w.cond = cond_apart(&w.cond, st)?;
            Cond::SomePlayer(w)
        }
        Cond::OpponentCount(f, op, n) => Cond::OpponentCount(others(f, st)?, *op, apart(n, st)?),
        Cond::OpponentHistory(..)
        | Cond::OpponentCounters(..)
        | Cond::ActivePlayerIs(PlayerRef::You)
        | Cond::MaxSpeed(PlayerRef::You)
        | Cond::During(..)
        | Cond::DayNight(_) => k.clone(),
        _ => return None,
    })
}

/// The set `s` of a zone's objects without the card itself, `None` for another kind of set or one
/// whose filter is not [`read`].
fn set_apart(s: &ObjSet, st: &Subtypes) -> Option<ObjSet> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = s
    else {
        return None;
    };
    Some(ObjSet::Zone {
        zone: *zone,
        players: *players,
        filter: if *zone == Zone::Battlefield {
            read(filter.clone(), st)?
        } else {
            read(but_source(filter), st)?
        },
    })
}

/// `f`, which names its zone, without the card itself; the card is not on the battlefield.
fn others(f: &Filter, st: &Subtypes) -> Option<Filter> {
    match f {
        Filter::AllOf(v) if v.contains(&Filter::Zone(Zone::Battlefield)) => read(f.clone(), st),
        _ => read(but_source(f), st),
    }
}

/// `f` if the count ops can fill each fact it reads before the cast ([`fills::NUMBER`]). The player that
/// "some player" is at is a register to them, as the caster is.
fn read(f: Filter, st: &Subtypes) -> Option<Filter> {
    let of_you = crate::routine::bound_count::filter(&f, 0, Relation::You);
    compile_with(&of_you, Site::Routine, st, fills::NUMBER)
        .is_ok()
        .then_some(f)
}

/// `f` without the card itself.
fn but_source(f: &Filter) -> Filter {
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    Filter::AllOf(vec![f.clone(), other])
}

/// The row of the condition `k` of a permission to play a card (CR 601.3), asked as the card is about
/// to be played: `None` for one that asks for more than [`cond_apart`] knows.
pub(crate) fn asked(k: &Cond, st: &Subtypes) -> Option<Row> {
    crate::replace::turn::repl_cond(&cond_apart(k, st)?, st, false).ok()
}
