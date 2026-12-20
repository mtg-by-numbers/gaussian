//! `gx-compile::routine::validate`: post-emission routine checks.
//!
//! Refuses a per-object anonymous yes/no loop: a choice over objects is one
//! pick list, never a yes/no per object (Doc 27 Slice 3, #3117, #3153, #6266).
//!
//! | Loop | Refused when | Allowed |
//! |---|---|---|
//! | `FOR_EACH_OBJ` | a `CHOOSE_MAY` in its span or natural loop | its filter carries `atom::EVENT_GROUP` (for example `evmember::each` around `explore`, CR 603.2, 608.2h: the triggering event's subject) |
//! | `FOR_EACH_IN` | a `CHOOSE_MAY` in its natural loop (to a `NEXT #head`) | one object each: every way into the head is a one-card `TAKE_TOP` into the looped set (clash's per-seat card, CR 701.30c); no `NEXT #head` (the body sees the first object only: explore, reveal until); the yes/no is the single pile pick (CR 700.3) |
//!
//! Design: [27-decision-api.md](../../../../docs/hld/27-decision-api.md#pick-lists).

use crate::filter::Refusal;
use crate::layout::Row;
use gx_prog::filter::Filter;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};

/// Refusal returned when a routine emits `CHOOSE_MAY` inside a non-`EVENT_GROUP`
/// `FOR_EACH_OBJ` loop or a `FOR_EACH_IN` loop over more than one object.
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

/// The `NEXT #head` pcs of the loop at `head`.
fn loop_tails(head: usize, ops: &[Op]) -> Vec<usize> {
    ops.iter()
        .enumerate()
        .filter_map(|(pc, &op)| {
            let ins = Instr::decode(op).ok()?;
            (ins.op == Opcode::Next && matches!(ins.args[0], Arg::Imm(h) if usize::from(h) == head))
                .then_some(pc)
        })
        .collect()
}

/// Whether a `CHOOSE_MAY` that `counts` lies in `head`'s natural loop: reached
/// from `head + 1` without the head and reaching a `NEXT #head`.
fn natural_loop_has_choose_may(
    head: usize,
    ops: &[Op],
    succs: &[[Option<usize>; 2]],
    preds: &[Vec<usize>],
    counts: impl Fn(usize) -> bool,
) -> bool {
    let tails = loop_tails(head, ops);
    if tails.is_empty() {
        return false;
    }
    let fwd = forward_reachable(head + 1, head, succs);
    let bwd = back_reachable(head, &tails, preds);
    ops.iter()
        .enumerate()
        .any(|(pc, op)| op.opcode == Opcode::ChooseMay as u8 && fwd[pc] && bwd[pc] && counts(pc))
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
    (head + 1..span_end).any(|pc| ops[pc].opcode == Opcode::ChooseMay as u8)
        || natural_loop_has_choose_may(head, ops, succs, preds, |_| true)
}

/// Whether `op` is a `TAKE_TOP` of at most one card into the set `set`.
fn is_one_card_take(op: Op, set: Arg) -> bool {
    matches!(
        Instr::decode(op),
        Ok(Instr { op: Opcode::TakeTop, args: [s, _, Arg::Imm(n)] }) if s == set && n & 0x7fff <= 1
    )
}

/// Whether the `FOR_EACH_IN` at `head` over `set` loops over one object each
/// time: every way into the head is a one-card `TAKE_TOP` into `set`.
fn one_object(head: usize, set: Arg, ops: &[Op], preds: &[Vec<usize>]) -> bool {
    let into: Vec<usize> = preds[head].iter().copied().filter(|&p| p < head).collect();
    into.len() == preds[head].len()
        && !into.is_empty()
        && into.iter().all(|&p| is_one_card_take(ops[p], set))
}

/// Whether the `CHOOSE_MAY` at `pc` is the single pile pick (CR 700.3): yes
/// keeps the two piles, no swaps them through a spare set
/// (`JUMP_IF rK, #pc+5` and three `SET_OP` copies), one choice between two sets.
fn is_pile_pick(ops: &[Op], pc: usize) -> bool {
    let at = |k: usize| ops.get(k).and_then(|&o| Instr::decode(o).ok());
    let (Some(may), Some(jump)) = (at(pc), at(pc + 1)) else {
        return false;
    };
    may.op == Opcode::ChooseMay
        && jump.op == Opcode::JumpIf
        && jump.args[0] == may.args[0]
        && jump.args[1] == Arg::Imm(u16::try_from(pc + 5).unwrap_or(u16::MAX))
        && (pc + 2..pc + 5)
            .all(|k| at(k).is_some_and(|i| i.op == Opcode::SetOp && i.args[2] == Arg::Imm(1)))
}

/// Refuses any `CHOOSE_MAY` inside a `FOR_EACH_OBJ` loop whose filter does not
/// include `atom::EVENT_GROUP`, or inside a `FOR_EACH_IN` loop over more than
/// one object that is not the single pile pick.
pub fn check_routine(ops: &[Op], adds: usize, words: &[u32]) -> Result<(), Refusal> {
    let has = |code: Opcode| ops.iter().any(|o| o.opcode == code as u8);
    if !has(Opcode::ChooseMay) || !(has(Opcode::ForEachObj) || has(Opcode::ForEachIn)) {
        return Ok(());
    }
    let (succs, preds) = build_cfg(ops);
    for (head, &op) in ops.iter().enumerate() {
        let Ok(ins) = Instr::decode(op) else {
            continue;
        };
        let refused = match (ins.op, ins.args) {
            (Opcode::ForEachObj, [_, Arg::Imm(filter_idx), Arg::Imm(end)]) => {
                !is_event_group(filter_idx, adds, words)
                    && loop_has_choose_may(head, usize::from(end), ops, &succs, &preds)
            }
            (Opcode::ForEachIn, [_, set, _]) => {
                !one_object(head, set, ops, &preds)
                    && natural_loop_has_choose_may(head, ops, &succs, &preds, |pc| {
                        !is_pile_pick(ops, pc)
                    })
            }
            _ => false,
        };
        if refused {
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
