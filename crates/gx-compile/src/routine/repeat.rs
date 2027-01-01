//! `gx-compile::routine::repeat`: `Effect::Repeat`, the same instruction done a number of times,
//! one after the other: "investigate that many times", "it explores X times" (CR 608.2c).
//!
//! | IR | Ops |
//! |---|---|
//! | `Repeat(n, body)` | `LOAD rL, n`; `LE rD, rL, #0`; `JUMP_IF rD, #end`; the body; `SUB rL, rL, #1`; `JUMP` to the `LE` |
//! | `Again(None)` | `JUMP #pass`; at `pass`, before the first effect: `LOAD rK, #0` and `SET_OP sK, sK, #0` for each register the body uses |
//! | `Again(n)` | first of all `LOAD rL, n`; `LE rD, rL, #0`; `JUMP_IF rD, #end`; then for each `Again` `SUB rL, rL, #1`; `LE rD, rL, #0`; `JUMP_IF_NOT rD, #pass` |
//!
//! A trigger's "if" in front of the process is tested once, before the first pass ([`tested`]).
//!
//! The number is read once, before the first time (CR 608.2h); 0 or less is no time (CR 107.1b).
//!
//! Each time is an event of its own: nothing here opens a batch, so inside one it refuses. A body
//! that leaves something for a later instruction to read refuses too. `Again` is the last thing its
//! pass does and stands in no loop, so nothing is open where it jumps; a pass that reads what the one
//! before it did would read an empty register. The step budget of a resolution stops a body with no
//! choice that goes on for ever.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{Compiled, Text, amount, flow};
use crate::filter::Refusal;
use crate::toggle::on;
use gx_ir::effect::{Body, Effect, KeywordAct};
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
        Effect::CreateTokens(_)
        | Effect::Proliferate(_)
        | Effect::Explore(_)
        | Effect::AddPart { .. } => true,
        // CR 701.53a: the counters of the token that this time made, which is the newest set of them.
        Effect::AddCounters { on, .. } => matches!(on, gx_ir::filter::ObjSet::Created(_)),
        Effect::KeywordAct(k) => matches!(
            **k,
            KeywordAct::TimeTravel
                | KeywordAct::Did(..)
                | KeywordAct::ExtraTurn(_)
                | KeywordAct::SkipNext { .. }
                | KeywordAct::OpenAttraction(_)
        ),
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
    super::created::lines(body, c, t)?;
    t.lines.push(format!("SUB r{left}, r{left}, #1"));
    // Wrong compile (scenario mutant, CR 701.16a): once, whatever the number.
    if !on("investigate-counted-once") {
        t.lines.push(format!("JUMP #{head}"));
    }
    let end = t.pc();
    flow::fill(t, exit, format!("JUMP_IF r{done}, #{end}"));
    Ok(())
}

/// Where a pass of a body done again begins, and the registers that hold how many passes are left
/// and whether that is none.
#[derive(Clone, Copy)]
pub(super) struct Pass {
    head: usize,
    /// First line of the pass body, after the register/set clears emitted by [`open`].
    pub(super) body: usize,
    left: Option<(u8, u8)>,
}

/// The [`Effect::Again`]s that end a pass of `list`, wherever they stand: last in it, in the last
/// arm of an `If`, or in the last choice or clash (CR 608.2c, 608.2d, 701.30d).
fn ends(list: &[Effect], out: &mut Vec<Option<Value>>) {
    match list.last() {
        Some(Effect::Again(n)) => out.push(n.clone()),
        Some(Effect::If {
            then, otherwise, ..
        }) => {
            ends(otherwise, out);
            ends(then, out);
        }
        Some(Effect::May(v) | Effect::MayBy(_, v)) => ends(v, out),
        Some(Effect::KeywordAct(k)) => {
            if let KeywordAct::Clash { won, lost, .. } = &**k {
                ends(won, out);
                ends(lost, out);
            }
        }
        _ => {}
    }
}

/// Whether the body `b` is done again; refuses one that is not at the end of its pass, where what
/// follows would be left out.
pub(super) fn repeats(b: &Body) -> Result<bool, Refusal> {
    let all = crate::walk::all(&b.effects);
    let all = all.iter().filter(|e| matches!(e, Effect::Again(_))).count();
    let mut last = Vec::new();
    ends(&b.effects, &mut last);
    if all != last.len() || last.iter().any(|n| *n != last[0]) {
        return Err("engine:repeat process inside".into());
    }
    Ok(all > 0)
}

/// Compiles the "if" that a trigger's body done again begins with, before its first pass: it is tested once, as
/// the ability resolves (CR 603.4, 608.2c). Returns how many effects that was.
pub(super) fn tested(b: &Body, c: &mut Compiled, t: &mut Text<'_>) -> Result<usize, Refusal> {
    match b.effects.first() {
        Some(e @ Effect::Intervening(_)) if repeats(b)? => super::line(e, c, t).map(|()| 1),
        _ => Ok(0),
    }
}

/// Begins a body done again: its number read once, and the registers `regs` emptied as each pass
/// begins. The jump to the end, if it has a number, is [`close`]'s.
pub(super) fn open(
    b: &Body,
    regs: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<(usize, u8)>, Refusal> {
    let mut last = Vec::new();
    ends(&b.effects, &mut last);
    let Some(n) = last.first() else {
        return Ok(None);
    };
    let (mut left, mut exit) = (None, None);
    if let Some(n) = n {
        let from = amount(n, c, t)?;
        let (l, done) = (t.reg()?, t.reg()?);
        t.lines.push(format!("LOAD r{l}, {from}"));
        t.lines.push(format!("LE r{done}, r{l}, #0"));
        exit = Some((flow::hole(t), done));
        left = Some((l, done));
    }
    let head = t.pc();
    // An instruction a pass skips leaves nothing behind: not what the pass before it had (CR 608.2c).
    let k = regs & 15;
    t.lines
        .extend((t.next..k).map(|k| format!("LOAD r{k}, #0")));
    t.lines
        .extend((0..regs >> 4).map(|k| format!("SET_OP s{k}, s{k}, #0")));
    t.again = Some(Pass {
        head,
        body: t.lines.len(),
        left,
    });
    Ok(exit)
}

/// Compiles `Effect::Again`.
pub(super) fn again(t: &mut Text<'_>) -> Result<(), Refusal> {
    let Some(Pass { head, left, .. }) = t.again.filter(|_| !t.batched && t.bound.is_empty()) else {
        return Err("engine:repeat process inside".into());
    };
    // Wrong compile (scenario mutant, CR 608.2c): the process is done once.
    if on("repeat-process-once") {
        return Ok(());
    }
    let Some((left, done)) = left else {
        t.lines.push(format!("JUMP #{head}"));
        return Ok(());
    };
    // Wrong compile (scenario mutant, CR 608.2c): there is no end to the number of times.
    if !on("repeat-process-uncounted") {
        t.lines.push(format!("SUB r{left}, r{left}, #1"));
    }
    t.lines.push(format!("LE r{done}, r{left}, #0"));
    t.lines.push(format!("JUMP_IF_NOT r{done}, #{head}"));
    Ok(())
}

/// The end of a body done again a number of times, where 0 times go.
pub(super) fn close(exit: Option<(usize, u8)>, t: &mut Text<'_>) {
    if let Some((at, done)) = exit {
        let end = t.pc();
        flow::fill(t, at, format!("JUMP_IF r{done}, #{end}"));
    }
}
