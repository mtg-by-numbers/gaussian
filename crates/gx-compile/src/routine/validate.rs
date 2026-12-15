//! `gx-compile::routine::validate`: post-emission routine checks.
//!
//! Refuses a per-object anonymous yes/no loop: `CHOOSE_MAY` inside a
//! `FOR_EACH_OBJ` loop whose filter does not carry `atom::EVENT_GROUP`
//! (Doc 27 Slice 3, #3117, #3153). A `FOR_EACH_OBJ` over `atom::EVENT_GROUP`
//! (for example `evmember::each` around `explore`, CR 603.2, 608.2h) loads
//! the triggering event's subject and is allowed.
//!
//! Design: [27-decision-api.md](../../../../docs/hld/27-decision-api.md#pick-lists).

use crate::filter::Refusal;
use crate::layout::Row;
use gx_prog::filter::Filter;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};

/// Refusal returned when a routine emits `CHOOSE_MAY` inside a non-`EVENT_GROUP`
/// `FOR_EACH_OBJ` loop.
pub const CHOOSE_MAY_IN_OBJ_LOOP: &str = "compile:choose may in object loop";

/// Whether `filter_idx` decodes to a filter carrying `atom::EVENT_GROUP`.
fn is_event_group(filter_idx: u16, adds: usize, words: &[u32]) -> bool {
    usize::from(filter_idx)
        .checked_sub(adds)
        .and_then(|off| words.get(off..))
        .and_then(Filter::decode)
        .is_some_and(|f| f.is_event_group())
}

/// Control-flow successors (at most two) of the op at `pc`.
fn op_succs(op: Op, pc: usize, len: usize) -> [Option<usize>; 2] {
    let next = (pc + 1 < len).then_some(pc + 1);
    let Ok(ins) = Instr::decode(op) else {
        return [next, None];
    };
    let target = |arg: Arg| match arg {
        Arg::Imm(p) if usize::from(p) < len => Some(usize::from(p)),
        _ => None,
    };
    match ins.op {
        Opcode::Ret | Opcode::Return => [None, None],
        Opcode::Jump => [target(ins.args[0]), None],
        Opcode::JumpIf | Opcode::JumpIfNot => [next, target(ins.args[1])],
        Opcode::ForEachObj | Opcode::ForEachSeat | Opcode::ForEachIn => [next, target(ins.args[2])],
        Opcode::Next => {
            let back = match ins.args[0] {
                Arg::Imm(h) if usize::from(h) + 1 < len => Some(usize::from(h) + 1),
                _ => None,
            };
            [next, back]
        }
        _ => [next, None],
    }
}

/// Forward successor list and reverse predecessor list for `ops`.
fn build_cfg(ops: &[Op]) -> (Vec<[Option<usize>; 2]>, Vec<Vec<usize>>) {
    let len = ops.len();
    let mut succs = Vec::with_capacity(len);
    let mut preds = vec![Vec::new(); len];
    for (pc, &op) in ops.iter().enumerate() {
        let s = op_succs(op, pc, len);
        for dst in s.into_iter().flatten() {
            preds[dst].push(pc);
        }
        succs.push(s);
    }
    (succs, preds)
}

/// Nodes reachable from `start` without entering `stop`.
fn forward_reachable(start: usize, stop: usize, succs: &[[Option<usize>; 2]]) -> Vec<bool> {
    let mut seen = vec![false; succs.len()];
    if start >= succs.len() || start == stop {
        return seen;
    }
    let mut stack = vec![start];
    seen[start] = true;
    while let Some(u) = stack.pop() {
        for v in succs[u].into_iter().flatten() {
            if v != stop && !seen[v] {
                seen[v] = true;
                stack.push(v);
            }
        }
    }
    seen
}

/// Natural loop body of `head` (entry `head + 1`) from its `NEXT #head` pcs:
/// walks predecessors backward, stopping at `head + 1` and never entering `head`.
fn back_reachable(head: usize, tails: &[usize], preds: &[Vec<usize>]) -> Vec<bool> {
    let entry = head + 1;
    let mut seen = vec![false; preds.len()];
    let mut stack = Vec::new();
    for &t in tails {
        if t < preds.len() && t != head && !seen[t] {
            seen[t] = true;
            stack.push(t);
        }
    }
    while let Some(u) = stack.pop() {
        if u == entry {
            continue;
        }
        for &p in &preds[u] {
            if p != head && !seen[p] {
                seen[p] = true;
                stack.push(p);
            }
        }
    }
    seen
}

/// Whether `head`'s `FOR_EACH_OBJ` body (syntactic span or natural loop to
/// `NEXT #head`) contains any `CHOOSE_MAY`.
fn loop_has_choose_may(
    head: usize,
    end: usize,
    ops: &[Op],
    succs: &[[Option<usize>; 2]],
    preds: &[Vec<usize>],
) -> bool {
    let span_end = end.min(ops.len());
    if (head + 1..span_end).any(|pc| ops[pc].opcode == Opcode::ChooseMay as u8) {
        return true;
    }
    let tails: Vec<usize> = ops
        .iter()
        .enumerate()
        .filter_map(|(pc, &op)| {
            let ins = Instr::decode(op).ok()?;
            (ins.op == Opcode::Next && matches!(ins.args[0], Arg::Imm(h) if usize::from(h) == head))
                .then_some(pc)
        })
        .collect();
    if tails.is_empty() {
        return false;
    }
    let fwd = forward_reachable(head + 1, head, succs);
    let bwd = back_reachable(head, &tails, preds);
    ops.iter()
        .enumerate()
        .any(|(pc, op)| op.opcode == Opcode::ChooseMay as u8 && fwd[pc] && bwd[pc])
}

/// Refuses any `CHOOSE_MAY` inside a `FOR_EACH_OBJ` loop whose filter does not
/// include `atom::EVENT_GROUP`.
pub fn check_routine(ops: &[Op], adds: usize, words: &[u32]) -> Result<(), Refusal> {
    if !ops.iter().any(|o| o.opcode == Opcode::ChooseMay as u8)
        || !ops.iter().any(|o| o.opcode == Opcode::ForEachObj as u8)
    {
        return Ok(());
    }
    let (succs, preds) = build_cfg(ops);
    for (head, &op) in ops.iter().enumerate() {
        let Ok(ins) = Instr::decode(op) else {
            continue;
        };
        if ins.op != Opcode::ForEachObj {
            continue;
        }
        let [_, Arg::Imm(filter_idx), Arg::Imm(end)] = ins.args else {
            continue;
        };
        if is_event_group(filter_idx, adds, words) {
            continue;
        }
        if loop_has_choose_may(head, usize::from(end), ops, &succs, &preds) {
            return Err(CHOOSE_MAY_IN_OBJ_LOOP.into());
        }
    }
    Ok(())
}

/// Assembles `text` onto `c` and validates the resulting routine.
pub(super) fn finish(mut c: super::Compiled, text: &str) -> Result<super::Compiled, Refusal> {
    c.ops = super::assemble_text(text)?;
    check_routine(&c.ops, c.adds.len(), &c.words)?;
    Ok(c)
}

/// Validates every routine of a compiled face [`Row`]: spell, activated
/// abilities and triggered abilities (including hand-lowered mechanic routines).
pub(crate) fn finish_row(row: Row) -> Result<Row, Refusal> {
    check_routine(&row.ops, row.adds.len(), &row.words)?;
    for a in &row.abilities {
        check_routine(&a.ops, a.adds.len(), &a.words)?;
    }
    for t in &row.triggers {
        check_routine(&t.ops, t.adds.len(), &t.words)?;
    }
    Ok(row)
}
