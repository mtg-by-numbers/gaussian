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
use gx_ir::arith::Expr;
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
    // CR 603.2: asked as the event occurs alone, so is each of its members.
    if let C::OnEvent(x) = k {
        let each = |v: &[C]| v.iter().map(|m| C::OnEvent(Box::new(m.clone()))).collect();
        return match &**x {
            C::All(v) => pair(&C::All(each(v)), on, st, why),
            C::Any(v) => pair(&C::Any(each(v)), on, st, why),
            _ => Err(why),
        };
    }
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
        name_watch(x, r, &mut listed, st)?;
    }
    Ok((row, rows))
}

/// Lists the watch the condition `k` asks for, if any, in `listed`, and names it in the row `r`
/// of `k`, which has it as the first.
pub(crate) fn name_watch(
    k: &C,
    r: &mut Cond,
    listed: &mut Vec<tally::Watch>,
    st: &Subtypes,
) -> Result<(), Refusal> {
    if let Some(id) = watched(k).and_then(|e| history::own_watch(e, listed, st)) {
        let id = id?;
        r.filter.clauses[0].want += u128::from(id - tally::watch_local(0));
    }
    Ok(())
}

/// Lists in `listed` the watches the members of `k` ask for, in the order [`pair`] names them, for a
/// routine that holds no op of `k`.
pub(in crate::routine::flow) fn list_watches(
    k: &C,
    listed: &mut Vec<tally::Watch>,
    st: &Subtypes,
) -> Result<(), Refusal> {
    let all = match k {
        C::All(v) | C::Any(v) => v.as_slice(),
        one => core::slice::from_ref(one),
    };
    let mut ids =
        (all.iter().filter_map(watched)).filter_map(|e| history::own_watch(e, listed, st));
    ids.try_for_each(|id| id.map(|_| ()))
}

/// The expression a condition compares with a number, or `None`.
pub(super) fn watched(k: &C) -> Option<&Expr> {
    match k {
        C::Compare(Value::Expr(e), ..) | C::Compare(_, _, Value::Expr(e)) => Some(e),
        C::Not(x) | C::OnEvent(x) => watched(x),
        _ => None,
    }
}

/// The refusal of `Not` of a compound.
fn refuse_not<T>() -> Result<T, Refusal> {
    Err("engine:intervening if Not of a compound".into())
}
