//! `gx-core::exec::route` (cr2-seams): every op the router sends to a family
//! file still ends the routine `Unsupported`, one test per family file
//! (`exec/{game_end,turns,status,delay,query,token_ops,exchange}.rs` and the
//! Choose ops through `exec/choice.rs`). A lane that builds an op removes
//! it from its family's list here in the same change.

gx_alloc::install!();

use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode, Slot};
use gx_state::event::{Event, Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::n4;
use gx_view::derive::{NoProgram, PullCx};

/// A log that counts nothing.
struct Quiet;

impl FullLog for Quiet {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
}

/// A chance source nothing draws from.
struct Never;

impl ChanceSource for Never {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
}

/// Runs the one op `op` (no operands) as a routine; the error it ends with.
fn ends_with(op: Opcode) -> Result<(), ExecError> {
    let mut g = Box::new(n4::Store::EMPTY);
    g.header.seat_fields[0] = 2;
    let mut d = Box::new(n4::Derived::ZERO);
    let mut x = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    // Each operand the first of these its slot accepts.
    let mut args = [Arg::None; 3];
    for (a, slot) in args.iter_mut().zip(op.info().slots) {
        *a = [Arg::None, Arg::Reg(0), Arg::Imm(0), Arg::Const(0)]
            .into_iter()
            .find(|c| {
                c.mode()
                    .map_or(matches!(slot, Slot::None), |m| slot.accepts(m))
            })
            .expect("some operand fits the slot");
    }
    let word = Instr::new(op, args[0], args[1], args[2])
        .encode()
        .expect("encodes");
    let ops = [word, Op::ZERO];
    let routine = Routine {
        ops: &ops,
        consts: &[],
    };
    let mut staged = [Event::ZERO; 8];
    let mut payload = [0u16; 8];
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoProgram, &mut *x),
        },
    );
    ex.run::<Full, Quiet, n4::Store, Never>(&mut g, &mut d, &mut Quiet, &mut Never, &routine, 10)
        .map(|_| ())
}

fn all_unsupported(ops: &[Opcode]) {
    for &op in ops {
        assert_eq!(ends_with(op), Err(ExecError::Unsupported(op)), "{op:?}");
    }
}

/// `exec/game_end.rs`: its ops are not built yet.
#[test]
fn game_end_ops_are_unsupported() {
    all_unsupported(&[Opcode::WinGame, Opcode::DrawGame, Opcode::Restart]);
}

/// `exec/turns.rs`: its ops are not built yet.
#[test]
fn turns_ops_are_unsupported() {
    all_unsupported(&[
        Opcode::AddTurn,
        Opcode::AddStep,
        Opcode::SkipNext,
        Opcode::EndTurn,
        Opcode::EndCombat,
        Opcode::EnterAttacking,
        Opcode::RemoveFromCombat,
    ]);
}

/// `exec/status.rs`: its ops are not built yet.
#[test]
fn status_ops_are_unsupported() {
    all_unsupported(&[
        Opcode::PhaseOut,
        Opcode::PhaseAll,
        Opcode::Designate,
        Opcode::Undesignate,
    ]);
}

/// `exec/delay.rs`: its ops are not built yet.
#[test]
fn delay_ops_are_unsupported() {
    all_unsupported(&[Opcode::Delay, Opcode::Reflex]);
}

/// `exec/query.rs`: its ops are not built yet.
#[test]
fn query_ops_are_unsupported() {
    all_unsupported(&[
        Opcode::HasSubtype,
        Opcode::NameShares,
        Opcode::NameDiffers,
        Opcode::NamesDistinct,
        Opcode::BasePt,
        Opcode::WasSorceryTiming,
        Opcode::TargetCount,
        Opcode::TargetsAny,
        Opcode::TargetsOnly,
        Opcode::Follow,
        Opcode::Link,
        Opcode::Note,
        Opcode::Reveal,
        Opcode::LookAt,
    ]);
}

/// `exec/token_ops.rs`: its ops are not built yet.
#[test]
fn token_ops_ops_are_unsupported() {
    all_unsupported(&[Opcode::CreateEmblem, Opcode::Manifest]);
}

/// `exec/exchange.rs`: its ops are not built yet.
#[test]
fn exchange_ops_are_unsupported() {
    all_unsupported(&[Opcode::ExchangeControl]);
}

/// `exec/choice.rs`: the ops it has not built yet (`CHOOSE_OBJ` is built:
/// the 101 scenarios run it).
#[test]
fn choice_ops_are_unsupported() {
    all_unsupported(&[
        Opcode::Target,
        Opcode::ChooseSeat,
        Opcode::ChooseNumber,
        Opcode::ChooseValue,
        Opcode::ChooseRandom,
    ]);
}
