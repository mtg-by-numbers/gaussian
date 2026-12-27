//! `gx-compile::routine::flow::row::compound`: an intervening "if" that is
//! `Any` or `All` of two conditions the trigger row tests one at a time
//! (CR 603.4). The row's `Cond` is [`cond::ANY_OF`] or [`cond::ALL_OF`] and
//! the two members ride beside it (`layout::TriggerRow::members`); the
//! routine's head tests the same condition again on resolution (CR 603.4,
//! 608.2a: `flow::cmps::retest`). Refused by name: a third member
//! (`engine:intervening if Any of more than two`), a compound inside a
//! compound (`... of a compound`), and `Not` of a compound.

use super::super::cmps::early;
use super::{fold, fold_row};
use crate::filter::{Refusal, Subtypes};
use crate::routine::m1p::history;
use gx_ir::arith::{Expr, WatchEdge};
use gx_ir::filter::Filter;
use gx_ir::flow::Cond as C;
use gx_ir::value::Value;
use gx_prog::spell::{Cond, On, cond, tally};

/// The name `Any` or `All` of `k`, for a refusal.
fn name(k: &C) -> &'static str {
    match k {
        C::All(_) => "All",
        _ => "Any",
    }
}

/// The row `Cond` of one member `x` of the compound `outer`.
fn member(x: &C, outer: &C, on: Option<On>, st: &Subtypes) -> Result<Cond, Refusal> {
    if let Some(row) = early(x, on, st)? {
        return Ok(row);
    }
    match fold(x) {
        Ok(f) => fold_row(f, on, st),
        Err(_) if matches!(x, C::All(_) | C::Any(_)) => Err(format!(
            "engine:intervening if {} of a compound",
            name(outer)
        )),
        Err(r) => Err(r),
    }
}

/// The compound row `Cond` of `k` and its two members, when `k` is an `Any`
/// or `All` of exactly two conditions; `why` (the fold's refusal of `k`)
/// otherwise, or the named refusal of a wider or nested compound.
pub(super) fn pair(
    k: &C,
    on: Option<On>,
    st: &Subtypes,
    why: Refusal,
) -> Result<(Cond, [Cond; 2]), Refusal> {
    let (kind, v) = match k {
        C::All(v) => (cond::ALL_OF, v),
        C::Any(v) => (cond::ANY_OF, v),
        C::Not(x) if matches!(**x, C::All(_) | C::Any(_)) => return refuse_not(),
        _ => return Err(why),
    };
    let [a, b] = v.as_slice() else {
        return if v.len() > 2 {
            Err(format!(
                "engine:intervening if {} of more than two",
                name(k)
            ))
        } else {
            Err(why)
        };
    };
    let row = Cond { kind, ..Cond::NONE };
    let mut rows = [member(a, k, on, st)?, member(b, k, on, st)?];
    // A member's row names its own first watch; the routine, which tests `a` and then `b`, lists
    // the watches of both, the same one once.
    let mut listed = Vec::new();
    for (x, r) in [a, b].into_iter().zip(&mut rows) {
        if let Some((edge, f)) = watched(x) {
            let id = history::watch_of_source(edge, f, &mut listed, st)?;
            r.filter.clauses[0].want += u128::from(id - tally::watch_local(0));
        }
    }
    Ok((row, rows))
}

/// The watch a condition compares with a number, or `None`.
fn watched(k: &C) -> Option<(WatchEdge, &Filter)> {
    match k {
        C::Compare(Value::Expr(e), ..) | C::Compare(_, _, Value::Expr(e)) => match &**e {
            Expr::Watched { edge, filter } | Expr::WatchedBy { edge, filter, .. } => {
                Some((*edge, filter))
            }
            _ => None,
        },
        C::Not(x) | C::OnEvent(x) => watched(x),
        _ => None,
    }
}

/// The refusal of `Not` of a compound.
fn refuse_not<T>() -> Result<T, Refusal> {
    Err("engine:intervening if Not of a compound".into())
}
