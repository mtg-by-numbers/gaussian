//! `gx-scenario::run::engine::program::cr2_choose`: the `choose` lane's card-table
//! words compiled for the engine. `row` runs for every def after the base
//! row is built; `link` once after the base links (the flow words have
//! wrapped their routines by then); `TRIGGERS` maps the lane's `triggered`
//! event words (`dsl::words::cr2_choose::TRIGGERS`).
//!
//! Under the `mutant::cr2_choose` engines the routines are read wrongly:
//! `ApnapOneSeat` turns the every-seat operand of `CHOOSE_OBJ`'s `LOAD`
//! into seat 0, `OptionalForced` turns `CHOOSE_MAY` into "answered yes",
//! `VoteSkipsStarter` drops the first seat from a `FOR_EACH_SEAT` and
//! `ChoiceIgnored` never takes a `JUMP_IF_NOT`, `ChoicesSwapped` swaps the
//! registers of a routine's first two `CHOOSE_OBJ`s.

use super::{Ids, Row, ScenarioProgram, TriggerWord};
use crate::dsl::Def;
use crate::run::engine::Mutation;
use crate::run::engine::mutant::cr2_choose::M;
use gx_core::control::choose::ALL_SEATS;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};

/// The `choose` lane's `triggered` event words.
pub(super) const TRIGGERS: &[TriggerWord] = &[];

/// `ops` with every instruction `f` returns a replacement for replaced.
fn rewrite(ops: &mut [Op], f: impl Fn(&Instr) -> Option<Instr>) {
    for op in ops.iter_mut() {
        if let Some(new) = Instr::decode(*op)
            .ok()
            .and_then(|i| f(&i))
            .and_then(|i| i.encode().ok())
        {
            *op = new;
        }
    }
}

/// `LOAD rN, #255` (the every-seat operand) becomes `LOAD rN, #0`.
fn one_seat(i: &Instr) -> Option<Instr> {
    let [d, Arg::Imm(v), t] = i.args else {
        return None;
    };
    (i.op == Opcode::Load && u32::from(v) == ALL_SEATS).then_some(Instr {
        op: i.op,
        args: [d, Arg::Imm(0), t],
    })
}

/// `CHOOSE_MAY rN, seat` becomes `LOAD rN, #1`.
fn forced(i: &Instr) -> Option<Instr> {
    let [d, _, t] = i.args;
    (i.op == Opcode::ChooseMay).then_some(Instr {
        op: Opcode::Load,
        args: [d, Arg::Imm(1), t],
    })
}

/// `FOR_EACH_SEAT r, #0, end` (every seat) becomes `#1` (every other seat).
fn skip_starter(i: &Instr) -> Option<Instr> {
    let [d, Arg::Imm(0), t] = i.args else {
        return None;
    };
    (i.op == Opcode::ForEachSeat).then_some(Instr {
        op: i.op,
        args: [d, Arg::Imm(1), t],
    })
}

/// `JUMP_IF_NOT r, #pc` becomes a load into a spare register: the branch
/// is never taken.
fn never_branch(i: &Instr) -> Option<Instr> {
    (i.op == Opcode::JumpIfNot).then_some(Instr {
        op: Opcode::Load,
        args: [Arg::Reg(6), Arg::Imm(0), Arg::None],
    })
}

/// `CHOOSE_OBJ r0, ..` becomes `CHOOSE_OBJ r1, ..` and the reverse: the
/// first pick lands where the second belongs.
fn swap_picks(i: &Instr) -> Option<Instr> {
    let [Arg::Reg(d), f, s] = i.args else {
        return None;
    };
    (i.op == Opcode::ChooseObj && d < 2).then(|| Instr {
        op: i.op,
        args: [Arg::Reg(1 - d), f, s],
    })
}

/// The `choose` lane's part of def `i`'s row.
pub(super) fn row(
    _d: &Def,
    _i: usize,
    _ids: &mut Ids,
    _mutation: Mutation,
    _row: &mut Row,
) -> Result<(), String> {
    Ok(())
}

/// The `choose` lane's links between rows, after every row is built.
pub(super) fn link(
    p: &mut ScenarioProgram,
    _defs: &[&Def],
    _ids: &mut Ids,
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    let f: fn(&Instr) -> Option<Instr> = match mutation {
        Mutation::Cr2Choose(M::ApnapOneSeat) => one_seat,
        Mutation::Cr2Choose(M::OptionalForced) => forced,
        Mutation::Cr2Choose(M::VoteSkipsStarter) => skip_starter,
        Mutation::Cr2Choose(M::ChoiceIgnored) => never_branch,
        Mutation::Cr2Choose(M::ChoicesSwapped) => swap_picks,
        _ => return Ok(()),
    };
    for row in &mut p.rows {
        rewrite(&mut row.ops, f);
    }
    Ok(())
}
