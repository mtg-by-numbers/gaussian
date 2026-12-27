//! `gx-compile::enter::grant_row`: one battlefield entry grant (CR 614.1c, 614.12) as a
//! program record, its amount a constant, a count, a read of its granter or a this-turn
//! tally of its granter's controller (CR 500.4).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Who, counter_id, grant_filter};
use crate::filter::{Refusal, Subtypes};
use crate::replace::ProgFilters;
use gx_ir::arith::Expr;
use gx_ir::enter::Grant as IrGrant;
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Cond as C;
use gx_ir::value::{Cmp, Value};
use gx_prog::enter::{Grant, grant_flags};

/// Compiles one IR [`IrGrant`] into a program [`Grant`] (CR 614.1c, 614.12).
pub(super) fn compile_grant(
    g: &IrGrant,
    st: &Subtypes,
    filters: &mut Vec<gx_prog::filter::Filter>,
) -> Result<Grant, Refusal> {
    let who = match grant_filter(&g.who, false, st) {
        Ok(who) if !who.other => who,
        Ok(_) => return Err("engine:entry grant".into()),
        Err(_) => filter_row(&g.who, st, filters)?,
    };
    let counter = counter_id(g.counter)?;
    let mut own = 0u8;
    let (n, per_types, per_subtype) = match &g.amount {
        // CR 500.4, 614.12: a this-turn tally, read once before the batch is written.
        Value::Expr(e) if matches!(&**e, Expr::TurnHistory(..)) => {
            own = grant_flags::TALLY;
            (1, tally(&g.amount)?, 0)
        }
        Value::When(..) => {
            own = grant_flags::TALLY;
            (tally_n(&g.amount)?, tally(&g.amount)?, 0)
        }
        // CR 614.1c, 208.1, 122.1: the amount is read from the granting
        // permanent once, before the batch is written (CR 614.12).
        Value::Expr(e) => {
            own = match &**e {
                Expr::Of(Prop::Toughness, ObjRef::Source) => grant_flags::GRANTER_TOUGHNESS,
                // Only its own kind: the engine reads the kind the grant adds.
                Expr::CountersOn(Some(k), ObjRef::Source) if *k == g.counter => {
                    grant_flags::GRANTER_COUNTERS
                }
                _ => return Err("engine:entry grant".into()),
            };
            // Wrong compile (CR 614.1c): the amount is dropped, one counter.
            if crate::toggle::on("granter-amount-dropped") {
                own = 0;
            }
            (1, 0, 0)
        }
        Value::Fixed(n) => (
            u8::try_from(*n)
                .ok()
                .filter(|&n| n > 0)
                .ok_or("engine:entry grant")?,
            0,
            0,
        ),
        Value::Count(set) => {
            let ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            } = &**set
            else {
                return Err("engine:entry grant".into());
            };
            let per = grant_filter(filter, true, st)?;
            if per.nontoken || per.other {
                return Err("engine:entry grant".into());
            }
            // The counted permanent's test is a printed subtype or card type;
            // the chosen type is only the entering object's (CR 607.2).
            if per.chosen || (per.subtype == 0 && per.types_any == 0) {
                return Err("engine:entry grant".into());
            }
            (1, per.types_any, per.subtype)
        }
        _ => return Err("engine:entry grant".into()),
    };
    Ok(Grant {
        types_any: who.types_any,
        subtype: who.subtype,
        counter,
        n,
        per_types,
        per_subtype,
        flags: own
            | if who.chosen {
                grant_flags::CHOSEN_TYPE
            } else {
                0
            }
            // CR 111.1, 614.12: "nontoken creatures" skip a token as it enters.
            | if who.nontoken {
                grant_flags::NONTOKEN
            } else {
                0
            },
    })
}

/// What a type and a subtype can't say, as a filter row of the face (CR 614.1c, 614.12): the
/// objects its controller will control only, and no choice its granter made (CR 607.2).
fn filter_row(
    f: &Filter,
    st: &Subtypes,
    filters: &mut Vec<gx_prog::filter::Filter>,
) -> Result<Who, Refusal> {
    let yours = matches!(f, Filter::AllOf(all) if all.contains(&Filter::Controller(Relation::You)));
    if !yours {
        return Err("engine:entry grant".into());
    }
    if !as_it_enters(f) {
        return Err("engine:entry grant filter".into());
    }
    let code = ProgFilters::new(st, filters).code(f)?;
    if filters
        .last()
        .is_none_or(gx_prog::filter::Filter::reads_chosen)
    {
        return Err("engine:entry grant chosen".into());
    }
    Ok(Who {
        types_any: 0,
        subtype: code,
        chosen: false,
        nontoken: false,
        other: false,
    })
}

/// Whether every part of `f` is one the engine reads for an object that is still to enter: its
/// characteristics and who will control it (CR 614.12). How it was cast, whether it is a token and
/// whether it is face down are no parts of that reading, so they refuse.
fn as_it_enters(f: &Filter) -> bool {
    match f {
        Filter::AllOf(all) | Filter::AnyOf(all) => all.iter().all(as_it_enters),
        Filter::Not(f) => as_it_enters(f),
        Filter::Type(_)
        | Filter::Subtype(_)
        | Filter::Supertype(_)
        | Filter::Colour(_)
        | Filter::Colourless
        | Filter::Multicoloured
        // A choice its granter made refuses by its own name in `filter_row`.
        | Filter::ChosenColour
        | Filter::Controller(Relation::You)
        | Filter::SameObject(ObjRef::Source)
        | Filter::Compare(Prop::ManaValue, _, Value::Fixed(_)) => true,
        _ => false,
    }
}

/// The tally a grant reads: the creatures that died under the controller's
/// control, or the life lost (the latter only beside an opponent).
fn tally_id(h: gx_ir::arith::History) -> Result<u16, Refusal> {
    use gx_ir::arith::History;
    match h {
        History::CreatureDiedControlled | History::LifeLost => crate::routine::m1p::history::id(h),
        _ => Err("engine:entry grant".into()),
    }
}

/// The tally id a grant's amount reads (CR 500.4): the controller's own tally of the creatures that
/// died under their control, or, for "as long as an opponent lost life this turn" (CR 102.2, 119.3),
/// the life lost by some opponent, as `Value::When` of a count at least 1.
fn tally(v: &Value) -> Result<u16, Refusal> {
    match v {
        Value::Expr(e) => match &**e {
            Expr::TurnHistory(PlayerSet::One(PlayerRef::You), h) => tally_id(*h),
            _ => Err("engine:entry grant".into()),
        },
        Value::When(c, _) => match &**c {
            C::OpponentHistory(h, Cmp::Ge, Value::Fixed(1)) => {
                Ok(tally_id(*h)? | gx_prog::spell::tally::ANY_OPPONENT)
            }
            _ => Err("engine:entry grant".into()),
        },
        _ => Err("engine:entry grant".into()),
    }
}

/// The counters a `Value::When` grant adds while its condition holds.
fn tally_n(v: &Value) -> Result<u8, Refusal> {
    match v {
        Value::When(_, n) => match **n {
            Value::Fixed(n) => u8::try_from(n)
                .ok()
                .filter(|&n| n > 0)
                .ok_or_else(|| "engine:entry grant".into()),
            _ => Err("engine:entry grant".into()),
        },
        _ => Err("engine:entry grant".into()),
    }
}
