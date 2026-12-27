//! `gx-compile::routine::flow::row::standing`: the controller's life or number of objects against
//! that of each opponent (CR 603.4, 119.1, 402.3) as a trigger row, and its party and devotion
//! (CR 700.8a, 700.5) against a number.
//!
//! | Condition | Row |
//! |---|---|
//! | your number `>` the greatest of your opponents | `value` [`cond::NONE_LEVEL`]: "more cards in hand than each opponent" |
//! | your number `>=` that, or `=` or `>=` the greatest of all players | [`cond::NONE_AHEAD`]: "the most life or tied for most life" |
//! | one or more opponents have fewer | [`cond::BEHIND`]: "more life than an opponent" |
//! | your party, your devotion against a number | [`cond::PARTY_SIZE`], [`cond::DEVOTION`] |
//!
//! The kind is [`cond::OPP_MORE_LIFE`] or [`cond::OPP_MORE_COUNT`]. The routine tests the same
//! condition again as the ability resolves. A count of yours that is not the one measured for the
//! others is no row.

use super::super::super::set_filter;
use super::super::cmps::{code, swap};
use crate::filter::{self, Refusal, Site, Subtypes};
use gx_ir::arith::Expr;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::{Cond as C, Measure};
use gx_ir::value::{Cmp, Value};
use gx_prog::spell::{Cond, cond};

/// The row of `k`, `None` when it is no such condition.
pub(in crate::routine) fn row(k: &C, st: &Subtypes) -> Result<Option<Cond>, Refusal> {
    let k = match k {
        C::OnEvent(x) => &**x,
        k => k,
    };
    let C::Compare(a, op, b) = k else {
        return Ok(None);
    };
    if let Some(row) = total(a, *op, b).or_else(|| total(b, swap(*op), a)) {
        return Ok(Some(row));
    }
    match against(a, *op, b, st)? {
        None => against(b, swap(*op), a, st),
        row => Ok(row),
    }
}

/// The row of your party or devotion compared with a number.
fn total(a: &Value, op: Cmp, b: &Value) -> Option<Cond> {
    let (Value::Expr(e), Value::Fixed(n)) = (a, b) else {
        return None;
    };
    let n = u8::try_from(*n).ok()?;
    let (kind, colours) = match &**e {
        Expr::PartySize(PlayerRef::You) => (cond::PARTY_SIZE, 0),
        Expr::Devotion(mask) => (cond::DEVOTION, *mask),
        _ => return None,
    };
    Some(Cond {
        kind,
        cmp: code(op),
        value: i16::from_le_bytes([n, colours]),
        ..Cond::NONE
    })
}

/// The row of your number `a` against the others' `b`.
fn against(a: &Value, op: Cmp, b: &Value, st: &Subtypes) -> Result<Option<Cond>, Refusal> {
    let of = |m: &Measure, form: i16| -> Result<Cond, Refusal> {
        Ok(match m {
            Measure::Life => Cond {
                kind: cond::OPP_MORE_LIFE,
                value: form,
                ..Cond::NONE
            },
            Measure::Count(f) => Cond {
                kind: cond::OPP_MORE_COUNT,
                filter: filter::compile(f, Site::Other, st)?,
                cmp: 0,
                value: form,
            },
        })
    };
    if let (Value::Expr(e), Value::Fixed(n)) = (a, b) {
        return match (&**e, op, *n) {
            (Expr::OpponentsWithFewer(m), Cmp::Ge, 1)
            | (Expr::OpponentsWithFewer(m), Cmp::Gt, 0) => of(m, cond::BEHIND).map(Some),
            _ => Ok(None),
        };
    }
    let Value::Expr(e) = b else {
        return Ok(None);
    };
    let Expr::AmongPlayers(true, m, who) = &**e else {
        return Ok(None);
    };
    let form = match (who, op) {
        (PlayerSet::Opponents(PlayerRef::You), Cmp::Gt) => cond::NONE_LEVEL,
        (PlayerSet::Opponents(PlayerRef::You), Cmp::Ge) => cond::NONE_AHEAD,
        (PlayerSet::All, Cmp::Eq | Cmp::Ge) => cond::NONE_AHEAD,
        _ => return Ok(None),
    };
    let row = of(m, form)?;
    let same = match (a, m) {
        (Value::Expr(e), Measure::Life) => **e == Expr::Life(PlayerRef::You),
        (Value::Count(s), Measure::Count(_)) => {
            let (f, excluded) = set_filter(s)?;
            excluded.is_empty() && filter::compile(&f, Site::Other, st)? == row.filter
        }
        _ => false,
    };
    Ok(same.then_some(row))
}
