//! `gx-scenario::run::engine::may`: `op NAME ... may`, an optional `op`
//! (CR 608.2d: "you may"; cr2-seams2). Only when a lane's `op_word` takes
//! `may` (`ext::Game::ext_op_word`); with none, `op ... may` stays
//! `not-impl`, as before.
//!
//! The op runs as the routine `CHOOSE_MAY r7, ctx.controller; JUMP_IF_NOT
//! r7, #3; OP; RET`. `CHOOSE_MAY` stops the run with a `FLOW` choice of the
//! acting seat (gx-core `exec::choice`). An `op` has no `Resolve` frame to
//! suspend, so the engine holds the run ([`MayOp`]) until that seat's next
//! decision verb, which must be `choose yes` or `choose no`: the answer goes
//! into `r7` and the routine runs on from the op after `CHOOSE_MAY`. While
//! it is held the choice is the open decision (`p1 choose`), and the
//! `decision` expectation reads it.

use super::{Game, Layout, not_impl, refused};
use crate::dsl::{Action, Arg, Verb};
use crate::run::Refusal;
use gx_core::exec::ExecError;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg as OpArg, Ctx, Instr, Opcode};

/// The register `CHOOSE_MAY` writes its answer to.
const ANSWER: u8 = 7;

/// An optional `op` waiting on its choice.
#[derive(Clone, Copy, Debug)]
pub(super) struct MayOp {
    ops: [Op; 5],
    /// The optional op's code, which the mutant snapshots read.
    code: Opcode,
    regs: [u32; 8],
    /// The op to run on from once the choice is made.
    pc: u16,
    /// The acting seat, whose routine it is.
    actor: u8,
    /// The seat that chooses.
    pub(super) seat: u8,
}

impl<G: Layout> Game<G> {
    /// Runs op `op` (`code` encoded, its registers `regs`) as `seat`'s
    /// optional action: it stops at the choice, which the engine then holds.
    pub(super) fn may_op(
        &mut self,
        seat: u8,
        code: Opcode,
        regs: [u32; 8],
        op: Op,
    ) -> Result<u32, Refusal> {
        let ins = |code, a, b| Instr::new(code, a, b, OpArg::None).encode();
        let head = [
            ins(
                Opcode::ChooseMay,
                OpArg::Reg(ANSWER),
                OpArg::Ctx(Ctx::Controller),
            ),
            ins(Opcode::JumpIfNot, OpArg::Reg(ANSWER), OpArg::Imm(3)),
        ];
        let [Ok(choose), Ok(jump)] = head else {
            return Err(refused("op ... may: the routine does not encode"));
        };
        let ops = [choose, jump, op, Op::ZERO, Op::ZERO];
        self.run_may(MayOp {
            ops,
            code,
            regs,
            pc: 0,
            actor: seat,
            seat,
        })
    }

    /// `choose yes|no` while an optional `op` is held: `None` when none is.
    pub(super) fn may_answer(&mut self, a: &Action) -> Option<Result<u32, Refusal>> {
        let m = self.may?;
        let yes = match (a.verb, a.args.as_slice()) {
            (Verb::Choose, [Arg::Word(w)]) if w == "yes" => 1,
            (Verb::Choose, [Arg::Word(w)]) if w == "no" => 0,
            _ => {
                return Some(Err(refused(format!(
                    "p{} may: answer choose yes or choose no",
                    m.seat + 1
                ))));
            }
        };
        if a.seat.0 != m.seat {
            return Some(Err(refused(format!(
                "p{} acts but p{} decides",
                a.seat.0 + 1,
                m.seat + 1
            ))));
        }
        self.may = None;
        let mut regs = m.regs;
        regs[usize::from(ANSWER)] = yes;
        Some(self.run_may(MayOp { regs, ..m }))
    }

    /// Runs a held optional `op` from its pc: held again at a choice.
    fn run_may(&mut self, m: MayOp) -> Result<u32, Refusal> {
        let before = self.before(Some(m.code), &m.regs);
        let r = self.exec_at(m.actor, m.regs, &m.ops, m.pc);
        self.after(before)?;
        match r? {
            (Ok(()), _) => Ok(1),
            (Err(ExecError::Choose { pc, seat, .. }), regs) => {
                self.may = Some(MayOp {
                    regs,
                    pc,
                    seat,
                    ..m
                });
                Ok(1)
            }
            (Err(ExecError::Unsupported(op)), _) => Err(not_impl(format!(
                "gx-core::exec does not run {} yet",
                op.name()
            ))),
            (Err(e), _) => Err(refused(format!("op ... may: {e:?}"))),
        }
    }
}
