//! `gx-compile::routine::repeat`: `Effect::Repeat`, the same instruction done a number of times,
//! one after the other: "investigate that many times", "time travel three times" (CR 608.2c).
//!
//! | IR | Ops |
//! |---|---|
//! | `Repeat(n, body)` | `LOAD rL, n`; `LE rD, rL, #0`; `JUMP_IF rD, #end`; the body; `SUB rL, rL, #1`; `JUMP` to the `LE` |
//!
//! The number is read once, before the first time (CR 608.2h); 0 or less is no time (CR 107.1b).
//! Each time is an event of its own: nothing here opens a batch, so inside one it refuses. A body
//! that leaves something for a later instruction to read refuses too.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{Compiled, Text, amount, flow};
use crate::filter::Refusal;
use crate::toggle::on;
use gx_ir::effect::{Effect, KeywordAct};
use gx_ir::value::Value;

/// Compiles `Effect::Repeat(n, body)`.
pub(super) fn line(
    n: &Value,
    body: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if t.batched {
        return Err("engine:repeat in a batch".into());
    }
    let alone = |e: &Effect| match e {
        Effect::CreateTokens(_) => true,
        Effect::KeywordAct(k) => matches!(**k, KeywordAct::TimeTravel),
        _ => false,
    };
    if !body.iter().all(alone) {
        return Err("engine:repeat body".into());
    }
    let from = amount(n, c, t)?;
    let (left, done) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{left}, {from}"));
    // Wrong compile (scenario mutant, CR 701.16a): a number of 0 is one time.
    if on("investigate-counted-at-least-once") {
        t.lines.push(format!("MAX r{left}, r{left}, #1"));
    }
    let head = t.pc();
    t.lines.push(format!("LE r{done}, r{left}, #0"));
    let exit = flow::hole(t);
    body.iter().try_for_each(|e| super::line(e, c, t))?;
    t.lines.push(format!("SUB r{left}, r{left}, #1"));
    // Wrong compile (scenario mutant, CR 701.16a): once, whatever the number.
    if !on("investigate-counted-once") {
        t.lines.push(format!("JUMP #{head}"));
    }
    let end = t.pc();
    flow::fill(t, exit, format!("JUMP_IF r{done}, #{end}"));
    Ok(())
}
