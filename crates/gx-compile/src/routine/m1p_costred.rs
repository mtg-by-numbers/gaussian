//! `gx-compile::routine::m1p_costred`: the M1P-13b lane's compile path: a
//! spell's own conditional cost reduction (CR 601.2f, 118.7).
//!
//! `Casting::If(cond, ReduceSelf(pips))` whose condition counts permanents on
//! the battlefield, "if you control N or more X" or "if there are N or more X
//! on the battlefield", becomes one counted `PER_TYPE` record with
//! `flag::AT_LEAST` and `at_least` N: the engine's counted walk
//! (`gx-core::control::cast::affinity`) applies `pips` once while the count
//! reaches N, read as the total cost is determined. X is card types (one, or
//! any of several) or one subtype.
//!
//! Refused by name, never read wrongly: another rule under the condition
//! (`engine:conditional cast cost rule`: an alternative or additional cost,
//! flash), another condition (`engine:conditional cast cost condition`), and
//! a count of another set or filter (`engine:conditional cast cost count`).

use crate::casting::{pips_of, type_mask};
use crate::filter::{Refusal, Subtypes};
use gx_ir::casting::Casting;
use gx_ir::filter::{Filter, ObjSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::{self as prog, flag};

/// The record of `Casting::If(cond, rule)` (CR 601.2f, 118.7).
pub(crate) fn conditional(
    cond: &Cond,
    rule: &Casting,
    st: &Subtypes,
) -> Result<prog::Casting, Refusal> {
    let Casting::ReduceSelf(pips) = rule else {
        return Err("engine:conditional cast cost rule".into());
    };
    let Cond::Compare(Value::Count(set), Cmp::Ge, Value::Fixed(n)) = cond else {
        return Err("engine:conditional cast cost condition".into());
    };
    let at_least =
        u8::try_from(*n).map_err(|_| "engine:conditional cast cost condition".to_owned())?;
    if at_least == 0 {
        return Err("engine:conditional cast cost condition".into());
    }
    let (mine, per_types, subtype) = counted(set, st)?;
    Ok(prog::Casting {
        flags: flag::REDUCE
            | flag::PER_TYPE
            | flag::AT_LEAST
            | if mine { 0 } else { flag::ANY_CONTROLLER },
        pips: pips_of(pips)?,
        per_types,
        subtype,
        at_least,
        ..Default::default()
    })
}

/// The battlefield count of `set`: whether only the caster's permanents
/// count, and the card-type mask or the subtype id they must have.
fn counted(set: &ObjSet, st: &Subtypes) -> Result<(bool, u16, u16), Refusal> {
    let bad = || "engine:conditional cast cost count".to_owned();
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err(bad());
    };
    let mut clauses = Vec::new();
    flatten(filter, &mut clauses);
    let mut mine = false;
    let mut rest = None;
    for c in clauses {
        match c {
            Filter::Permanent => {}
            Filter::Controller(Relation::You) if !mine => mine = true,
            _ if rest.is_none() => rest = Some(c),
            _ => return Err(bad()),
        }
    }
    match rest.ok_or_else(bad)? {
        Filter::Subtype(s) => Ok((mine, 0, st.id(s)?)),
        f => Ok((mine, type_mask(f).ok_or_else(bad)?, 0)),
    }
}

/// The clauses of `f`, nested `AllOf`s opened.
fn flatten<'a>(f: &'a Filter, out: &mut Vec<&'a Filter>) {
    match f {
        Filter::AllOf(xs) => xs.iter().for_each(|x| flatten(x, out)),
        x => out.push(x),
    }
}
