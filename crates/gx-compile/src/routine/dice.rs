//! `gx-compile::routine::dice`: a die rolled once and its result kept (CR 706).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `BindValue(k, RollDie(n))` | `ROLL rD, #n, ctx.controller`; `rD` is what `Bound(k)` reads for the rest of the resolution | 706.1a, 706.2, 706.4 |
//! | `BindValue(k, Add(RollDie(n), m))` | `ROLL`, then `ADD` of the modifier counted there | 706.2, 706.3b |
//! | either before `Reflexive` ("when you do") | the guard on `rD` (a roll that is ignored leaves it dead, CR 706.6), `REFLEX` with the result as its carried amount | 603.12, 706.4 |
//!
//! A results table is one `If` for each range over the one register, so
//! exactly one row applies (CR 706.3a).
//!
//! Design: [705-706 coins and dice](../../../../docs/rules/705-706-coins-and-dice.md).

use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::arith::Expr;
use gx_ir::effect::Effect;
use gx_ir::value::Value;

/// `ROLL` of one die by the controller; the operand holding its result.
pub(super) fn roll(sides: u16, t: &mut Text<'_>) -> Result<String, Refusal> {
    let d = t.reg()?;
    t.lines.push(format!("ROLL r{d}, #{sides}, ctx.controller"));
    Ok(format!("r{d}"))
}

/// Whether `v` is the roll of one die.
fn die(v: &Value) -> bool {
    matches!(v, Value::Expr(x) if matches!(**x, Expr::RollDie(_)))
}

/// A sum: of a roll and what is added to it ([`added`]), or of two numbers.
pub(super) fn add(
    a: &Value,
    b: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    if die(a) {
        return added(a, b, c, t);
    }
    super::arith::binary("ADD", a, b, c, t)
}

/// A roll and what is added to it (CR 706.2): the sum takes the roll's own
/// register, and what counted the modifier is free again.
fn added(roll: &Value, by: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let d = super::amount(roll, c, t)?;
    let mark = t.next;
    let m = super::amount(by, c, t)?;
    t.lines.push(format!("ADD {d}, {d}, {m}"));
    t.next = mark;
    Ok(d)
}

/// Whether effect `e` rolls a die.
pub(super) fn is(e: &Effect) -> bool {
    match e {
        Effect::BindValue(_, Value::Expr(x)) => match &**x {
            Expr::RollDie(_) => true,
            Expr::Add(a, _) => die(a),
            _ => false,
        },
        _ => false,
    }
}

/// The roll `e` before a reflexive trigger: its register says that it was
/// rolled, and is the amount the trigger's body reads (CR 603.12, 706.4).
pub(super) fn followed(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    super::line(e, c, t)?;
    let r = t.bound_values.last().ok_or("compile:reflexive index")?.1;
    t.done = Some(r);
    // Test-only wrong compile: the trigger forgets what was rolled.
    if !crate::toggle::on("die-result-not-carried") {
        t.carry = Some(r);
    }
    Ok(())
}
