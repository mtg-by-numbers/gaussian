//! `gx-core::exec::turns` (cr2-turns): `ADD_TURN`, `ADD_STEP` and `SKIP_NEXT` write the turn
//! plan (CR 500.7 to 500.11), `ADD_STEP` adds nothing on another seat's turn (CR 500.10a),
//! `END_COMBAT` outside the combat phase does nothing (CR 725.2g), and `REMOVE_FROM_COMBAT`
//! of an object in no combat does nothing (CR 506.4).

gx_alloc::install!();

use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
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

/// Runs the routine `ops` on `g` (two seats, seat 1 active); the routine's result.
fn run(g: &mut n4::Store, ops: &[Instr]) -> Result<(), ExecError> {
    let mut d = Box::new(n4::Derived::ZERO);
    let mut x = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    let mut words: Vec<Op> = ops.iter().map(|i| i.encode().expect("encodes")).collect();
    words.push(Op::ZERO);
    let routine = Routine {
        ops: &words,
        consts: &[],
    };
    let mut staged = [Event::ZERO; 8];
    let mut payload = [0u16; 8];
    let mut ex = Exec::new(
        Context::seats(0, 1),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoProgram, &mut *x),
        },
    );
    ex.regs.r[0] = 1;
    ex.run::<Full, dyn FullLog, n4::Store, Never>(g, &mut d, &mut Quiet, &mut Never, &routine, 10)
        .map(|_| ())
}

fn world() -> Box<n4::Store> {
    let mut g = Box::new(n4::Store::EMPTY);
    g.header.seat_fields[0] = 2;
    g.turn_plan.active = 1;
    g
}

fn one(op: Opcode, a: Arg, b: Arg) -> [Instr; 1] {
    [Instr::new(op, a, b, Arg::None)]
}

/// CR 500.7: `ADD_TURN` queues an extra turn for the seat.
#[test]
fn add_turn_queues_an_extra_turn() {
    let mut g = world();
    run(&mut g, &one(Opcode::AddTurn, Arg::Reg(0), Arg::None)).expect("runs");
    assert_eq!(g.turn_plan.n_extra(), 1);
    assert_eq!(g.turn_plan.extra_turns[0], 1);
}

/// CR 500.9: `ADD_STEP` adds a step after another; CR 500.10a: not on another seat's turn.
#[test]
fn add_step_adds_only_on_the_granting_seats_turn() {
    // Upkeep (1) after draw (2).
    let step = Arg::Imm(1 | 2 << 8);
    let mut g = world();
    run(&mut g, &one(Opcode::AddStep, step, Arg::Reg(0))).expect("runs");
    assert_eq!(g.turn_plan.n_ins(), 1);
    assert_eq!(g.turn_plan.inserted[..2], [1, 2]);
    let mut g = world();
    g.turn_plan.active = 0;
    run(&mut g, &one(Opcode::AddStep, step, Arg::Reg(0))).expect("runs");
    assert_eq!(g.turn_plan.n_ins(), 0);
}

/// CR 500.11: `SKIP_NEXT` sets the seat's skip bit; a step id past the table is refused.
#[test]
fn skip_next_sets_the_seats_bit() {
    let mut g = world();
    run(&mut g, &one(Opcode::SkipNext, Arg::Reg(0), Arg::Imm(2))).expect("runs");
    // One skip of kind 2 at seat 1, whatever the packing (a bit, or a 3-bit count).
    assert_ne!(g.turn_plan.skips[1], 0);
    assert_eq!(g.turn_plan.skips[0], 0);
    assert_eq!(g.turn_plan.skips[1].count_ones(), 1);
    let mut g = world();
    let r = run(&mut g, &one(Opcode::AddStep, Arg::Imm(99), Arg::Reg(0)));
    assert!(matches!(r, Err(ExecError::Operand { .. })), "{r:?}");
}

/// CR 725.2g: ending the combat phase in no combat phase does nothing; CR 506.4: an object
/// in no combat is not removed from it.
#[test]
fn no_combat_no_effect() {
    let mut g = world();
    g.turn_plan.cursor = 3;
    let ops = [Instr::new(
        Opcode::EndCombat,
        Arg::None,
        Arg::None,
        Arg::None,
    )];
    run(&mut g, &ops).expect("does nothing");
    run(
        &mut g,
        &one(Opcode::RemoveFromCombat, Arg::Reg(0), Arg::None),
    )
    .expect("does nothing");
}
