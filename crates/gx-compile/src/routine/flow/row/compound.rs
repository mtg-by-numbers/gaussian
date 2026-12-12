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
use gx_ir::flow::Cond as C;
use gx_prog::spell::{Cond, On, cond};

/// The name `Any` or `All` of `k`, for a refusal.
fn name(k: &C) -> &'static str {
    match k {
        C::All(_) => "All",
        _ => "Any",
    }
}

/// The row `Cond` of one member `x` of the compound `outer`.
fn member(x: &C, outer: &C, on: Option<On>, st: &Subtypes) -> Result<Cond, Refusal> {
    if let Some(row) = early(x, on)? {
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
    // #4400: a watched filter's row id is its routine's first watch, which
    // two members cannot both be.
    if format!("{k:?}").contains("Watched") {
        return Err(format!(
            "engine:intervening if {} of a watched filter",
            name(k)
        ));
    }
    let row = Cond { kind, ..Cond::NONE };
    Ok((row, [member(a, k, on, st)?, member(b, k, on, st)?]))
}

/// The refusal of `Not` of a compound.
fn refuse_not<T>() -> Result<T, Refusal> {
    Err("engine:intervening if Not of a compound".into())
}
