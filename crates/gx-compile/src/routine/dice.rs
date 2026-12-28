//! `gx-compile::routine::dice`: a die rolled once and its result kept (CR 706).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `BindValue(k, RollDie(n))` | `ROLL rD, #n, ctx.controller`; `rD` is what `Bound(k)` reads for the rest of the resolution | 706.1a, 706.2, 706.4 |
//! | `BindValue(k, Add(RollDie(n), m))` | `ROLL`, then `ADD` of the modifier counted there | 706.2, 706.3b |
//! | either before `Reflexive` ("when you do") | the guard on `rD` (a roll that is ignored leaves it dead, CR 706.6), `REFLEX` with the result as its carried amount | 603.12, 706.4 |
//! | `FlipCoins` | a loop of `FLIP rF, seat` (with `#1`, a flip that nobody wins or loses) and the counts of the flips won and lost in two registers | 705.1, 705.2 |
//!
//! Each flip is an event of its own, and what a trigger hears of one waits until the ability has
//! resolved. A series that ends with a flip lost is bounded by the op budget of a resolution
//! (`gx-core::control::resolve::BUDGET`), thousands of flips; a run of wins that long has a chance
//! below 1 in 2 to the 5,000th, and the game then stops by that limit's name.
//!
//! Each instruction to roll ends with one record that the player rolled ([`heard`]), which a trigger on
//! one or more dice rolled hears once (CR 706.1, 603.2).
//!
//! A results table is one `If` for each range over the one register, so
//! exactly one row applies (CR 706.3a).
//!
//! Design: [705-706 coins and dice](../../../../docs/rules/705-706-coins-and-dice.md).

use super::flow::{fill, hole};
use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::arith::Expr;
use gx_ir::effect::{Effect, FlipTimes, Flips};
use gx_ir::value::Value;
use gx_prog::enter::{DESIGNATE_ACT, acts};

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

/// The coins of `f`, flipped one after the other (CR 705.1, 705.2): heads is 0, and what the player
/// calls.
fn flips(f: &Flips, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:coin flips in a batch".into());
    }
    let seat = super::value::player(&f.who, t)?;
    let (won, lost) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{won}, #0"));
    t.lines.push(format!("LOAD r{lost}, #0"));
    let mark = t.next;
    let flip = |r: u8, t: &mut Text<'_>| {
        let end = if f.called { "" } else { ", #1" };
        t.lines.push(format!("FLIP r{r}, {seat}{end}"));
    };
    if let FlipTimes::Number(n) = &f.times {
        let from = super::amount(n, c, t)?;
        let (left, coin) = (t.reg()?, t.reg()?);
        t.lines.push(format!("LOAD r{left}, {from}"));
        let head = t.pc();
        t.lines.push(format!("LE r{coin}, r{left}, #0"));
        let exit = hole(t);
        flip(coin, t);
        t.lines.push(format!("ADD r{lost}, r{lost}, r{coin}"));
        t.lines.push(format!("EQ r{coin}, r{coin}, #0"));
        t.lines.push(format!("ADD r{won}, r{won}, r{coin}"));
        t.lines.push(format!("SUB r{left}, r{left}, #1"));
        t.lines.push(format!("JUMP #{head}"));
        let end = t.pc();
        fill(t, exit, format!("JUMP_IF r{coin}, #{end}"));
    } else {
        let coin = t.reg()?;
        let head = t.pc();
        flip(coin, t);
        t.lines.push(format!("EQ r{coin}, r{coin}, #0"));
        t.lines.push(format!("ADD r{won}, r{won}, r{coin}"));
        // Test-only wrong compile (CR 705.2): the first flip is the last.
        let once = crate::toggle::on("coin-flipped-once");
        if f.times == FlipTimes::UntilLostOrStopped {
            // CR 608.2d: after a flip won the player chooses whether to go on.
            let over = hole(t);
            // Test-only wrong compile (CR 608.2d): the player always goes on.
            t.lines
                .push(if crate::toggle::on("coin-series-never-asks") {
                    format!("LOAD r{coin}, #1")
                } else {
                    format!("CHOOSE_MAY r{coin}, {seat}")
                });
            t.lines.push(format!("JUMP_IF r{coin}, #{head}"));
            let stop = hole(t);
            let end = t.pc();
            fill(t, over, format!("JUMP_IF_NOT r{coin}, #{end}"));
            t.lines.push(format!("LOAD r{lost}, #1"));
            let end = t.pc();
            fill(t, stop, format!("JUMP #{end}"));
        } else {
            if !once {
                t.lines.push(format!("JUMP_IF r{coin}, #{head}"));
            }
            t.lines.push(format!("LOAD r{lost}, #1"));
        }
    }
    t.next = mark;
    // Test-only wrong compile (CR 705.2): the flips lost are counted for those won.
    let wrong = crate::toggle::on("flips-lost-are-counted");
    let (won, lost) = if wrong { (lost, won) } else { (won, lost) };
    t.bound_values.push((Flips::WON, won));
    t.bound_values.push((Flips::LOST, lost));
    Ok(())
}

/// Records that `who` rolled, once for one instruction, with the highest result in register `r`; nothing
/// for a roll that was ignored, whose register is dead (CR 706.1, 706.2, 706.6).
pub(super) fn heard(who: &str, r: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Test-only wrong compile (CR 706.1): no trigger hears the roll.
    if crate::toggle::on("roll-not-heard") {
        return Ok(());
    }
    let mark = t.next;
    let v = t.reg()?;
    t.lines.push(format!("MUL r{v}, r{r}, #256"));
    t.lines.push(format!("ADD r{v}, r{v}, #{}", acts::ROLLED));
    t.lines
        .push(format!("DESIGNATE {who}, #{DESIGNATE_ACT}, r{v}"));
    t.next = mark;
    Ok(())
}

/// The roll `e` of one die kept as bound value `id`, and the record that its player rolled ([`heard`]).
fn bound(id: u8, e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let Effect::BindValue(_, v) = e else {
        return Err("compile:roll without a result".into());
    };
    super::arith::bind(id, v, c, t)?;
    let kept = t.bound_values.iter().rev().find(|b| b.0 == id);
    let r = kept.ok_or("compile:roll without a result")?.1;
    heard("ctx.controller", r, t)
}

/// Whether `e` is a line of this file: a die rolled or coins flipped.
pub(super) fn takes(e: &Effect) -> bool {
    matches!(e, Effect::FlipCoins(_)) || is(e)
}

/// The line of `e`, which [`takes`] named.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::FlipCoins(f) => flips(f, c, t),
        Effect::BindValue(id, _) => bound(*id, e, c, t),
        _ => Err("compile:no die or coin".into()),
    }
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
