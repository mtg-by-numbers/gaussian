//! `gx-compile::routine::m1p_raid`: the M1P-5b lane's compile path, "if you
//! attacked this turn" (raid; CR 508.1, 508.4, 603.4).
//!
//! | IR | Ops |
//! |---|---|
//! | `Cond::Compare(Expr(TurnHistory(One(You), Attacked)), op, Fixed(n))` in a routine | `GET` of `prop::ATTACKED_THIS_TURN` for the controller, then `EQ #0` for "didn't" |
//! | the same as an intervening "if" | the trigger row's `cond::ATTACKED_THIS_TURN`, value 1 ("attacked") or 0 ("didn't"), and the routine's resolution re-test above |
//!
//! The engine keeps one fact per seat, whether it declared an attacker this
//! turn (the combat header's `attacked_seats`; a creature put onto the
//! battlefield attacking never sets it, CR 508.4). So only a comparison that
//! asks "at least one" or "none" compiles; any other number, another player,
//! or the history as a number refuses by name.

use crate::filter::Refusal;
use crate::routine::{Text, player};
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond as C;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::prop;
use gx_prog::spell::{Cond, cond};

/// The lane's refusal: the history as a number, or a shape it does not read.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p raid not built".into())
}

/// The player whose attacks `v` counts, when `v` is the attack history.
fn history(v: &Value) -> Option<&PlayerSet> {
    match v {
        Value::Expr(e) => match &**e {
            Expr::TurnHistory(p, History::Attacked) => Some(p),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `l` is the attack history ([`compare`] reads the comparison).
pub(in crate::routine) fn is_history(l: &Value) -> bool {
    history(l).is_some()
}

/// `n op` against the attack history as "at least one" (`true`) or "none"
/// (`false`); any other number refuses.
fn at_least_one(op: Cmp, n: &Value) -> Result<bool, Refusal> {
    let Value::Fixed(n) = n else {
        return Err("engine:m1p raid number".into());
    };
    match (op, *n) {
        (Cmp::Ge, 1) | (Cmp::Gt, 0) | (Cmp::Ne, 0) => Ok(true),
        (Cmp::Lt, 1) | (Cmp::Le, 0) | (Cmp::Eq, 0) => Ok(false),
        _ => Err("engine:m1p raid number".into()),
    }
}

/// The player the history counts: the controller only.
fn you(p: &PlayerSet) -> Result<PlayerRef, Refusal> {
    match p {
        PlayerSet::One(PlayerRef::You) => Ok(PlayerRef::You),
        _ => Err("engine:m1p raid player".into()),
    }
}

/// The register holding 1 when the attack history `l` compares with `n` by
/// `op`, else 0: the controller's `prop::ATTACKED_THIS_TURN`, inverted for
/// "didn't" (CR 508.1, 508.4, 608.2h).
pub(in crate::routine) fn compare(
    l: &Value,
    op: Cmp,
    n: &Value,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let p = you(history(l).ok_or_else(|| Refusal::from("engine:m1p raid"))?)?;
    let attacked = at_least_one(op, n)?;
    let d = t.reg()?;
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces").
    if crate::toggle::on("raid-condition-dropped") {
        t.lines.push(format!("LOAD r{d}, #1"));
        return Ok(format!("r{d}"));
    }
    let seat = player(&p, t)?;
    t.lines
        .push(format!("GET r{d}, {seat}, #{}", prop::ATTACKED_THIS_TURN));
    if !attacked {
        t.lines.push(format!("EQ r{d}, r{d}, #0"));
    }
    Ok(format!("r{d}"))
}

/// The trigger row test of an intervening "if you attacked this turn" (or
/// "didn't", or its `Not`) `k`, tested when the event occurs (CR 603.4);
/// `None` for any other condition.
pub(in crate::routine) fn row(k: &C) -> Result<Option<Cond>, Refusal> {
    let (k, not) = match k {
        C::Not(x) => (&**x, true),
        _ => (k, false),
    };
    let C::Compare(l, op, n) = k else {
        return Ok(None);
    };
    let Some(p) = history(l) else {
        return Ok(None);
    };
    you(p)?;
    if crate::toggle::on("raid-condition-dropped") {
        return Ok(Some(Cond::NONE));
    }
    let attacked = at_least_one(*op, n)? != not;
    Ok(Some(Cond {
        kind: cond::ATTACKED_THIS_TURN,
        value: i16::from(attacked),
        ..Cond::NONE
    }))
}
