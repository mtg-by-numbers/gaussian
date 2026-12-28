//! `gx-compile::routine::m1p_castcond`: a way to cast that counts only while a
//! condition holds, the condition beside its packed record (CR 601.2f, 118.9,
//! 601.3d): `casting::Rows::conds`, served as `Program::cast_extra`.
//!
//! The condition is a row the engine answers with no event
//! (`cond::OUTSIDE_TRIGGER`), asked for the caster as the spell is begun or its
//! cost determined. The card may then still be where it is cast from, so a
//! count of a zone off the battlefield leaves the card itself out (CR 601.2a).
//! Any other kind of condition refuses.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#total-cost-6012f); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use crate::casting::{Rows, pips_of};
use crate::filter::{Refusal, Subtypes, zone_code};
use gx_ir::arith::{Expr, WatchEdge};
use gx_ir::casting::Casting;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::{Cond, Measure};
use gx_ir::value::Value;
use gx_prog::casting::{self as prog, flag};
use gx_prog::filter::cmp;
use gx_prog::spell::{Cond as Row, GENERIC, cond};

/// Appends the record of `If(k, rule)` and its condition to `rows`; `why`, the
/// packed records' refusal, for a rule or a condition not read this way.
pub(crate) fn row(
    k: &Cond,
    rule: &Casting,
    st: &Subtypes,
    rows: &mut Rows,
    why: Refusal,
) -> Result<(), Refusal> {
    let has = |f: fn(&prog::Casting) -> bool| rows.records.iter().any(f);
    let record = match rule {
        Casting::ReduceSelf(pips) => prog::Casting {
            flags: flag::REDUCE,
            pips: pips_of(pips)?,
            ..Default::default()
        },
        // CR 118.9a: one alternative cost; the stage pays one leg a cast.
        Casting::AlternativeCost(c)
            if !rows
                .records
                .iter()
                .any(|r| r.alternative() || r.alt.kind != 0) =>
        {
            crate::casting::alternative(c, st)?
        }
        // Flash while the condition holds: the flash-for record with no surcharge.
        Casting::FlashFor(m) if m.is_empty() && !has(prog::Casting::flash_for) => prog::Casting {
            flags: flag::FLASH_FOR,
            ..Default::default()
        },
        _ => return Err(why),
    };
    let Some(c) = asked(k, st) else {
        return Err(why);
    };
    push(record, c, rows)
}

/// Appends "cast this only if `k`" to `rows` (CR 601.3): a record that says nothing itself
/// (`prog::Casting::only_if`), the condition beside it. A face has one.
pub(crate) fn only_if(k: &Cond, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let why = || Refusal::from("engine:cast restriction condition");
    if rows.records.iter().any(prog::Casting::only_if) {
        return Err(why());
    }
    push(prog::Casting::NONE, asked(k, st).ok_or_else(why)?, rows)
}

/// Appends the permission `record` to cast the card from its owner's graveyard, held while `k` does
/// (CR 601.3, 113.6).
pub(crate) fn yard(
    record: prog::Casting,
    k: &Cond,
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let c = asked(k, st).ok_or("engine:graveyard cast condition")?;
    push(record, c, rows)
}

/// Appends `record` and the condition beside it to `rows`.
fn push(record: prog::Casting, c: Row, rows: &mut Rows) -> Result<(), Refusal> {
    let at = u8::try_from(rows.records.len())
        .ok()
        .filter(|&n| usize::from(n) < prog::MAX_PER_FACE)
        .ok_or("engine:casting records")?;
    rows.records.push(record);
    rows.conds.push((at, c));
    Ok(())
}

/// Whether `v` counts by one of the three states of a permanent that the packed record leaves out
/// ([`crate::filter::sites::unfilled`]), the count ops fill, and a reviewer has seen a real card
/// charge right for: a counter on it (CR 122.1), modified (CR 700.9), attacking the caster
/// (CR 508.1). Any other left-out fact, and a "not" of these three, keeps the record's refusal.
fn state_count(v: &Value) -> bool {
    fn known(f: &Filter) -> bool {
        match f {
            Filter::AllOf(all) => all.iter().all(known),
            Filter::Permanent
            | Filter::Type(_)
            | Filter::Attacking
            | Filter::Controller(Relation::You)
            | Filter::Counters { .. }
            | Filter::Modified
            | Filter::AttackingPlayer(Relation::You) => true,
            _ => false,
        }
    }
    matches!(v, Value::Count(s)
        if matches!(&**s, ObjSet::Zone { zone: Zone::Battlefield, filter, .. } if known(filter)))
}

/// Appends the record of a reduction by `v`, a number no packed count holds:
/// one `{1}` for each, counted as the total cost is determined by ops the
/// spell's routine keeps (`Rows::amount`). `why`, the packed counts' refusal,
/// for a number not read this way, or for a second one on a face.
pub(crate) fn amount(v: &Value, rows: &mut Rows, why: Refusal) -> Result<(), Refusal> {
    let own = !why.starts_with("engine:count reduction of ") || state_count(v);
    let counted = own && rows.amount.is_none() && !matches!(v, Value::Fixed(_));
    let Some(v) = apart(v).filter(|_| counted) else {
        return Err(why);
    };
    let mut record = prog::Casting {
        flags: flag::REDUCE | flag::VALUE,
        ..Default::default()
    };
    record.pips[GENERIC] = 1;
    let at = u8::try_from(rows.records.len())
        .ok()
        .filter(|&n| usize::from(n) < prog::MAX_PER_FACE && !rows.records.contains(&record))
        .ok_or("engine:casting records")?;
    rows.records.push(record);
    rows.amount = Some((at, v));
    Ok(())
}

/// `v` with the card itself left out of each count of a zone off the
/// battlefield (CR 601.2a: it is on the stack as the cost is determined), or
/// `None` for a number that may read such a zone another way, or an event.
fn apart(v: &Value) -> Option<Value> {
    let two = |a: &Value, b: &Value| Some((apart(a)?, apart(b)?));
    Some(match v {
        Value::Fixed(_) => v.clone(),
        Value::Count(s) => Value::Count(Box::new(set_apart(s)?)),
        Value::Expr(e) => Value::Expr(Box::new(match &**e {
            Expr::Sum(p, s) => Expr::Sum(*p, set_apart(s)?),
            Expr::Most(p, s) => Expr::Most(*p, set_apart(s)?),
            Expr::Least(p, s) => Expr::Least(*p, set_apart(s)?),
            Expr::CountersIn(k, s) => Expr::CountersIn(*k, set_apart(s)?),
            Expr::Distinct(s, p) => Expr::Distinct(set_apart(s)?, *p),
            Expr::LargestGroup(s, p) => Expr::LargestGroup(set_apart(s)?, *p),
            Expr::Add(a, b) => two(a, b).map(|(a, b)| Expr::Add(a, b))?,
            Expr::Sub(a, b) => two(a, b).map(|(a, b)| Expr::Sub(a, b))?,
            Expr::Mul(a, b) => two(a, b).map(|(a, b)| Expr::Mul(a, b))?,
            Expr::Max(a, b) => two(a, b).map(|(a, b)| Expr::Max(a, b))?,
            Expr::Min(a, b) => two(a, b).map(|(a, b)| Expr::Min(a, b))?,
            Expr::Life(_) | Expr::StartingLife(_) | Expr::AmongPlayers(_, Measure::Life, _) => {
                (**e).clone()
            }
            // The measure's filter names its zone.
            Expr::AmongPlayers(_, Measure::Count(f), _) if on_battlefield(f) => (**e).clone(),
            _ => return None,
        })),
        _ => return None,
    })
}

/// Whether every object `f` passes is on the battlefield.
fn on_battlefield(f: &Filter) -> bool {
    matches!(f, Filter::AllOf(v) if v.contains(&Filter::Zone(Zone::Battlefield)))
}

/// The set `s` of a zone's objects without the card itself, `None` for
/// another kind of set.
fn set_apart(s: &ObjSet) -> Option<ObjSet> {
    match s {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            ..
        } => Some(s.clone()),
        // The caster's own cards: another player's graveyard was never asked for.
        ObjSet::Zone {
            zone,
            players,
            filter,
        } if *zone == Zone::Exile || *players == Some(PlayerSet::One(PlayerRef::You)) => {
            Some(ObjSet::Zone {
                zone: *zone,
                players: *players,
                filter: but_source(filter),
            })
        }
        _ => None,
    }
}

/// `f` without the card itself.
fn but_source(f: &Filter) -> Filter {
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    Filter::AllOf(vec![f.clone(), other])
}

/// The row asked for `k`, `None` when a cast cannot ask it.
pub(crate) fn asked(k: &Cond, st: &Subtypes) -> Option<Row> {
    let (k, apart) = without_source(k);
    let c = crate::replace::turn::repl_cond(&k, st, false).ok()?;
    let counts = c.kind == cond::COUNT;
    let field = 1u8 << zone_code(Zone::Battlefield);
    if counts && !apart && !c.filter.only_zone(field) {
        return None;
    }
    // Only the kinds a card of the release asks and a scenario proves. The
    // tally a row compares is written for its program (`layout::Row`), and a
    // condition about the card has no object before the cast.
    let read = matches!(
        c.kind,
        cond::COUNT
            | cond::OPP_COUNT
            | cond::ACTIVE
            | cond::LIFE
            | cond::TURN_HISTORY
            | cond::MAX_SPEED
    );
    // "Zero or more" always holds: a lowering that lost its number.
    let always = c.kind != cond::ACTIVE && c.cmp == cmp::GE && c.value == 0;
    (read && !always).then_some(c)
}

/// `k` with the source left out of a count of a zone off the battlefield, and
/// whether it was.
fn without_source(k: &Cond) -> (Cond, bool) {
    match k {
        Cond::Not(x) => {
            let (x, apart) = without_source(x);
            (Cond::Not(Box::new(x)), apart)
        }
        Cond::Compare(Value::Count(set), op, n) => match &**set {
            ObjSet::Zone {
                zone,
                players,
                filter,
            } if *zone != Zone::Battlefield => {
                let set = ObjSet::Zone {
                    zone: *zone,
                    players: *players,
                    filter: but_source(filter),
                };
                (
                    Cond::Compare(Value::Count(Box::new(set)), *op, n.clone()),
                    true,
                )
            }
            _ => (k.clone(), false),
        },
        // CR 601.2i: a card still to be cast is no spell cast this turn, so each one is another.
        Cond::Compare(Value::Expr(e), op, n) => match &**e {
            Expr::Watched {
                edge: WatchEdge::Cast,
                filter,
            } => match super::history::but_source(filter) {
                Some(rest) => {
                    let all = Value::Expr(Box::new(super::history::casts_of(rest)));
                    (Cond::Compare(all, *op, n.clone()), true)
                }
                None => (k.clone(), false),
            },
            _ => (k.clone(), false),
        },
        _ => (k.clone(), false),
    }
}
