//! `gx-compile::routine::dice`: dice rolled and coins flipped, and what is kept of their results (CR 705, 706).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `BindValue(k, RollDie(n))` | `ROLL rD, #n, ctx.controller`; `rD` is what `Bound(k)` reads for the rest of the resolution | 706.1a, 706.2, 706.4 |
//! | `BindValue(k, Add(RollDie(n), m))` | `ROLL`, then `ADD` of the modifier counted there | 706.2, 706.3b |
//! | either before `Reflexive` ("when you do") | the guard on `rD` (a roll that is ignored leaves it dead, CR 706.6), `REFLEX` with the result as its carried amount | 603.12, 706.4 |
//! | `RollDice` | a loop of `ROLL`, or one for each die whose result is kept; after each, what the text counts of the results in a register | 706.1, 706.4 |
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
//! No card compiles yet that adds a die to an instruction and ignores the lowest. When one does, it
//! adds one die to the whole of `RollDice`, not one to each `ROLL` of the loop (CR 706.6).
//!
//! A results table is one `If` for each range over the one register, so
//! exactly one row applies (CR 706.3a).
//!
//! Design: [705-706 coins and dice](../../../../docs/rules/705-706-coins-and-dice.md).

use super::flow::{fill, hole};
use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::arith::Expr;
use gx_ir::effect::{Dice, Effect, FlipTimes, Flips, Kept};
use gx_ir::value::{Cmp, Value};
use gx_prog::enter::acts;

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

/// How far below 0 the highest result stands before the first die: no result with its modifiers comes near.
const NO_ROLL: u16 = 60_000;

/// The scratch registers of [`rolls`].
struct Rolls {
    /// The highest result; [`NO_ROLL`] below 0 while no die was rolled and counted.
    best: u8,
    /// The results there were, one bit for each face; none unless the different ones are counted.
    faces: Option<u8>,
    /// Free within one die.
    tmp: u8,
}

/// Encodes the summary descriptor for a batched `RollDice` into `c.words` and returns its offset
/// (`gx-core::exec::arith::CHANCE_BATCH_TAG`).
fn batch_desc(best: u8, keep: &[(Kept, u8)], c: &mut Compiled) -> Result<u16, Refusal> {
    let off = u16::try_from(c.words.len()).map_err(|_| "compile:dice words")?;
    if keep.len() > 7 {
        return Err("compile:dice kept count".into());
    }
    let flags = u32::from(crate::toggle::on("last-result-is-the-highest"))
        | u32::from(crate::toggle::on("total-is-the-highest-result")) << 1
        | u32::from(crate::toggle::on("even-results-are-odd")) << 2
        | u32::from(crate::toggle::on("equal-results-are-different")) << 3;
    let hdr = u32::from(best & 7) | ((keep.len() as u32) << 8) | (flags << 16);
    c.words.push(hdr);
    for &(k, r) in keep {
        let w = match k {
            Kept::Total => u32::from(r & 7),
            Kept::Different => u32::from(r & 7) | (1 << 3),
            Kept::Odd(false) => u32::from(r & 7) | (2 << 3),
            Kept::Odd(true) => u32::from(r & 7) | (3 << 3),
            Kept::Nth(i) => u32::from(r & 7) | (4 << 3) | (u32::from(i) << 8),
            Kept::Matching(cmp, n) => {
                let kind = match cmp {
                    Cmp::Eq => 5u32,
                    Cmp::Ne => 6,
                    Cmp::Lt => 7,
                    Cmp::Le => 8,
                    Cmp::Gt => 9,
                    Cmp::Ge => 10,
                };
                let n = i16::try_from(n).map_err(|_| "compile:dice match value")?;
                u32::from(r & 7) | (kind << 3) | (u32::from(n as u16) << 16)
            }
        };
        c.words.push(w);
    }
    Ok(off)
}

/// The dice of `x`, rolled together as one batch (CR 706.1, 706.2b, 706.6): replacements that add
/// an extra die and ignore the lowest apply once to the whole roll, modifiers apply to each kept
/// die, and ignored dice are neither counted nor heard by per-result triggers.
fn rolls(x: &Dice, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:dice in a batch".into());
    }
    let seat = super::value::player(&x.who, t)?;
    let mut keep = Vec::new();
    for &(id, k) in &x.keep {
        let r = t.reg()?;
        t.lines.push(format!("LOAD r{r}, #0"));
        keep.push((k, r));
        t.bound_values.push((id, r));
    }
    let mark = t.next;
    let different = keep.iter().any(|(k, _)| *k == Kept::Different);
    // One bit for each face in a register.
    if different && x.sides > 30 {
        return Err("engine:different results of large dice".into());
    }
    let s = Rolls {
        best: t.reg()?,
        faces: if different { Some(t.reg()?) } else { None },
        tmp: t.reg()?,
    };
    for r in [Some(s.best), s.faces].into_iter().flatten() {
        t.lines.push(format!("LOAD r{r}, #0"));
    }
    t.lines.push(format!("SUB r{0}, r{0}, #{NO_ROLL}", s.best));
    let nth = |k: &Kept| matches!(k, Kept::Nth(_));
    if crate::toggle::on("every-die-is-heard") && !keep.iter().any(|(k, _)| nth(k)) {
        let from = super::amount(&x.times, c, t)?;
        let (left, die) = (t.reg()?, t.reg()?);
        t.lines.push(format!("LOAD r{left}, {from}"));
        let head = t.pc();
        t.lines.push(format!("LE r{die}, r{left}, #0"));
        let exit = hole(t);
        t.lines.push(format!("SUB r{left}, r{left}, #1"));
        t.lines.push(format!("ROLL r{die}, #{}, {seat}", x.sides));
        counted(die, (&keep, &s), t)?;
        heard(&seat, die, t)?;
        t.lines.push(format!("JUMP #{head}"));
        let end = t.pc();
        fill(t, exit, format!("JUMP_IF r{die}, #{end}"));
    } else {
        batched_rolls(x, &seat, (&keep, &s), c, t)?;
    }
    // CR 706.6: nobody hears of an instruction whose dice were all ignored, or that had none.
    t.lines
        .push(format!("ADD r{}, r{}, #{}", s.tmp, s.best, NO_ROLL / 2));
    t.lines.push(format!("LT r{0}, r{0}, #0", s.tmp));
    let none = hole(t);
    heard(&seat, s.best, t)?;
    let end = t.pc();
    fill(t, none, format!("JUMP_IF r{}, #{end}", s.tmp));
    t.next = mark;
    Ok(())
}

/// Emits the batched `BATCH_OPEN`..`BATCH_CLOSE` die loop for `x` (CR 706.1, 706.2b, 706.6).
fn batched_rolls(
    x: &Dice,
    seat: &str,
    (keep, s): (&[(Kept, u8)], &Rolls),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if keep.iter().any(|(k, _)| matches!(k, Kept::Nth(_))) {
        let all = (0..).zip(keep).all(|(i, (k, _))| *k == Kept::Nth(i));
        if !all || i32::try_from(keep.len()).map(Value::Fixed) != Ok(x.times.clone()) {
            return Err("compile:dice kept one by one".into());
        }
    }
    let off = batch_desc(s.best, keep, c)?;
    let from = super::amount(&x.times, c, t)?;
    let (left, desc) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{left}, {from}"));
    t.lines.push(format!("LOAD r{desc}, #{off}"));
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(format!("LE r{}, r{left}, #0", s.tmp));
    let exit = hole(t);
    t.lines.push(format!("SUB r{left}, r{left}, #1"));
    t.lines.push(format!("ROLL r{desc}, #{}, {seat}", x.sides));
    t.lines.push(format!("JUMP #{head}"));
    let end = t.pc();
    fill(t, exit, format!("JUMP_IF r{}, #{end}", s.tmp));
    t.lines.push("BATCH_CLOSE".into());
    Ok(())
}

/// Counts the result in `r{die}`, unless its roll was ignored and the register is dead (CR 706.6).
fn counted(die: u8, (keep, s): (&[(Kept, u8)], &Rolls), t: &mut Text<'_>) -> Result<(), Refusal> {
    let tmp = s.tmp;
    // A comparison with a dead register is dead, and no jump follows one.
    t.lines.push(format!("LE r{tmp}, r{die}, r{die}"));
    let live = t.pc() + 2;
    t.lines.push(format!("JUMP_IF r{tmp}, #{live}"));
    let skip = hole(t);
    // Test-only wrong compile (CR 706.2): the last result stands for the highest.
    if crate::toggle::on("last-result-is-the-highest") {
        t.lines.push(format!("LOAD r{}, r{die}", s.best));
    } else {
        t.lines.push(format!("MAX r{0}, r{0}, r{die}", s.best));
    }
    for &(k, r) in keep {
        match k {
            // Test-only wrong compile (CR 706.4): the highest result stands for the total.
            Kept::Total if crate::toggle::on("total-is-the-highest-result") => {
                t.lines.push(format!("MAX r{r}, r{r}, r{die}"));
            }
            Kept::Total => t.lines.push(format!("ADD r{r}, r{r}, r{die}")),
            Kept::Different => new_face(die, r, s, t)?,
            Kept::Matching(cmp, n) => {
                let (op, a, b) = match cmp {
                    Cmp::Eq => ("EQ", format!("r{die}"), format!("#{n}")),
                    Cmp::Ne => ("NE", format!("r{die}"), format!("#{n}")),
                    Cmp::Lt => ("LT", format!("r{die}"), format!("#{n}")),
                    Cmp::Le => ("LE", format!("r{die}"), format!("#{n}")),
                    Cmp::Gt => ("LT", format!("#{n}"), format!("r{die}")),
                    Cmp::Ge => ("LE", format!("#{n}"), format!("r{die}")),
                };
                t.lines.push(format!("{op} r{tmp}, {a}, {b}"));
                t.lines.push(format!("ADD r{r}, r{r}, r{tmp}"));
            }
            Kept::Odd(odd) => {
                // The remainder by 2: 1 for an odd result.
                t.lines.push(format!("DIV r{tmp}, r{die}, #2"));
                t.lines.push(format!("MUL r{tmp}, r{tmp}, #2"));
                t.lines.push(format!("SUB r{tmp}, r{die}, r{tmp}"));
                // Test-only wrong compile (CR 706.4): odd results are taken for even ones.
                if !odd && !crate::toggle::on("even-results-are-odd") {
                    t.lines.push(format!("EQ r{tmp}, r{tmp}, #0"));
                }
                t.lines.push(format!("ADD r{r}, r{r}, r{tmp}"));
            }
            Kept::Nth(_) => return Err("compile:dice kept one by one".into()),
        }
    }
    let end = t.pc();
    fill(t, skip, format!("JUMP #{end}"));
    Ok(())
}

/// Adds 1 to `r{r}` when no die before had the result in `r{die}`.
fn new_face(die: u8, r: u8, s: &Rolls, t: &mut Text<'_>) -> Result<(), Refusal> {
    let faces = s.faces.ok_or("compile:dice kept one by one")?;
    let mark = t.next;
    let (bit, tmp) = (t.reg()?, s.tmp);
    super::proliferate::pow2(t, bit, die, tmp);
    let more = t.reg()?;
    // Whether `faces` has the bit: odd once divided by it.
    t.lines.push(format!("DIV r{tmp}, r{faces}, r{bit}"));
    t.lines.push(format!("DIV r{more}, r{tmp}, #2"));
    t.lines.push(format!("MUL r{more}, r{more}, #2"));
    t.lines.push(format!("SUB r{tmp}, r{tmp}, r{more}"));
    let known = hole(t);
    t.lines.push(format!("ADD r{faces}, r{faces}, r{bit}"));
    t.lines.push(format!("ADD r{r}, r{r}, #1"));
    let end = t.pc();
    fill(t, known, format!("JUMP_IF r{tmp}, #{end}"));
    t.next = mark;
    Ok(())
}

/// Records that `who` rolled, once for one instruction, with the highest result in register `r`; nothing
/// for a roll that was ignored, whose register is dead (CR 706.1, 706.2, 706.6).
pub(super) fn heard(who: &str, r: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Test-only wrong compile (CR 706.1): no trigger hears the roll.
    if crate::toggle::on("roll-not-heard") {
        return Ok(());
    }
    super::acts::did_with(who, acts::ROLLED, &format!("r{r}"), t)
}

/// One effect that flips or rolls: coins, dice whose results are kept, or one die in a bound value.
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::FlipCoins(f) => flips(f, c, t),
        Effect::RollDice(x) => rolls(x, c, t),
        Effect::BindValue(id, v) => bound(*id, v, c, t),
        _ => Err("compile:roll without a result".into()),
    }
}

/// The roll `e` of one die kept as bound value `id`, and the record that its player rolled ([`heard`]).
fn bound(id: u8, v: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    super::arith::bind(id, v, c, t)?;
    let kept = t.bound_values.iter().rev().find(|b| b.0 == id);
    let r = kept.ok_or("compile:roll without a result")?.1;
    heard("ctx.controller", r, t)
}

/// Whether `e` is a line of this file: a die or dice rolled, or coins flipped.
pub(super) fn takes(e: &Effect) -> bool {
    matches!(e, Effect::FlipCoins(_) | Effect::RollDice(_)) || is(e)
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
