//! `gx-compile::casting::measure`: a spell's own reduction by a measure of the
//! permanents its caster controls (CR 601.2f, 118.7a): `gx_prog::casting::measure`.
//!
//! | `Expr` | Record |
//! |---|---|
//! | `Most(p, s)`, `Sum(p, s)` | `VALUE` with the code of the greatest or the total `p`, the set's filter in `alt` |
//! | `Distinct(s, p)` of names, colours or basic land types | `VALUE` with that code |
//! | `Mul(k, n)`, `k` a constant of 1 to 255 | the record of `n`, `{k}` for each |
//!
//! Every other value is `engine:value reduction`. [`ability`] is the same for an
//! activated ability's own reduction ("this ability costs {X} less to
//! activate", CR 602.2b), a `leg::REDUCE_EACH` with a measure in its count.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#total-cost-6012f); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_ir::arith::{DistinctProp, Expr};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::value::Value;
use gx_prog::casting::{self as prog, flag, measure};
use gx_prog::spell::{Leg, leg};

use super::{GENERIC, Refusal, Subtypes, by_count, counted};

use crate::routine::m1p::costred;

fn not_built() -> Refusal {
    "engine:value reduction".into()
}

/// The record of the reduction of `{1}` for each unit of `e`.
pub(super) fn row(e: &Expr, st: &Subtypes) -> Result<prog::Casting, Refusal> {
    if let Expr::Mul(Value::Fixed(k), n) = e {
        return times(*k, n, st);
    }
    let (set, what) = code(e).ok_or_else(not_built)?;
    of(set, what, st)
}

/// The set `e` measures and the code of the measure.
fn code(e: &Expr) -> Option<(&ObjSet, u16)> {
    Some(match e {
        Expr::Most(Prop::Power, s) => (s, measure::MOST_POWER),
        Expr::Most(Prop::Toughness, s) => (s, measure::MOST_TOUGHNESS),
        Expr::Most(Prop::ManaValue, s) => (s, measure::MOST_MANA_VALUE),
        Expr::Sum(Prop::Power, s) => (s, measure::TOTAL_POWER),
        Expr::Sum(Prop::Toughness, s) => (s, measure::TOTAL_TOUGHNESS),
        Expr::Sum(Prop::ManaValue, s) => (s, measure::TOTAL_MANA_VALUE),
        Expr::Distinct(s, DistinctProp::Colours) => (s, measure::COLOURS),
        Expr::Distinct(s, DistinctProp::BasicLandTypes) => (s, measure::LAND_TYPES),
        Expr::Distinct(s, DistinctProp::Names) => (s, measure::NAMES),
        _ => return None,
    })
}

/// The record of measure `what` over the battlefield set `set`.
fn of(set: &ObjSet, what: u16, st: &Subtypes) -> Result<prog::Casting, Refusal> {
    let mut r = counted(flag::VALUE, 0, what);
    r.alt.filter = costred::filtered(set, st).map_err(|e| match e.as_str() {
        costred::COUNT => not_built(),
        _ => e,
    })?;
    Ok(r)
}

/// The record of `n` with `{k}` off for each unit.
fn times(k: i32, n: &Value, st: &Subtypes) -> Result<prog::Casting, Refusal> {
    let k = u8::try_from(k)
        .ok()
        .filter(|&k| k > 0)
        .ok_or_else(not_built)?;
    let mut r = match n {
        Value::Count(set) => by_count(set, st)?,
        Value::Expr(e) if !matches!(**e, Expr::Mul(..)) => row(e, st)?,
        _ => return Err(not_built()),
    };
    // Wrong compile (scenario mutant): one generic for each unit.
    if !crate::toggle::on("reduction-factor-dropped") {
        r.pips[GENERIC] = k;
    }
    Ok(r)
}

/// The leg of an activated ability's own reduction by `v` (CR 601.2f, 602.2b,
/// 118.7a).
pub(crate) fn ability(v: &Value, st: &Subtypes) -> Result<Leg, Refusal> {
    let bad = || "engine:activation value reduction".to_owned();
    let field = |set: &ObjSet| {
        costred::filtered(set, st).map_err(|e| if e == costred::COUNT { bad() } else { e })
    };
    let any = gx_prog::filter::Filter::ANY;
    let (what, arg, filter) = match v {
        Value::Count(set) => match &**set {
            // CR 404.1: the activator's own graveyard.
            ObjSet::Zone {
                zone: Zone::Graveyard,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter,
            } => (measure::GRAVEYARD, 0, yard(filter, st)?),
            set => (measure::OBJECTS, 0, field(set)?),
        },
        Value::Expr(e) => match &**e {
            Expr::CountersOn(Some(k), ObjRef::Source) => (
                measure::SOURCE_COUNTERS,
                crate::routine::counter::of(*k)?,
                any,
            ),
            Expr::PartySize(PlayerRef::You) => (measure::PARTY, 0, any),
            e => {
                let (set, what) = code(e).ok_or_else(bad)?;
                (what, 0, field(set)?)
            }
        },
        _ => return Err(bad()),
    };
    Ok(Leg {
        kind: leg::REDUCE_EACH,
        n: measure::leg(what, arg),
        filter,
    })
}

/// The filter of the graveyard cards counted.
fn yard(f: &gx_ir::filter::Filter, st: &Subtypes) -> Result<gx_prog::filter::Filter, Refusal> {
    let f = crate::filter::compile_with(f, crate::filter::Site::Other, st, u16::MAX)?;
    match crate::filter::sites::unfilled(&f) {
        Some(fact) => Err(format!("engine:count reduction of {fact}")),
        None => Ok(f),
    }
}
