//! Deep-stack `END_TURN` / `END_COMBAT` tests (CR 725.1b, 725.2b).
//!
//! Verifies that `exile_stack` flushes in chunks bounded by both the caller's
//! staging slice and `replace::MAX_ROWS`, so stacks deeper than either limit
//! still exile every spell, cease every ability, and set the pending-end mark.

gx_alloc::install!();

use gx_core::control::step::id;
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_core::replace;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Opcode, assemble};
use gx_state::event::{EmitStore, Event, Purpose, SourceFlag, emit, next_batch};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::scratch::n8::Scratch;
use gx_state::store::{ObjRef, n8};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{NoProgram, PullCx};

const SPELL: u16 = 1;

struct Quiet;

impl FullLog for Quiet {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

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

fn store_with_stack(
    spells: usize,
    abilities: usize,
    cursor: u8,
) -> (Box<n8::Store>, Box<n8::Derived>, Vec<ObjRef>) {
    let mut g = Box::new(n8::Store::EMPTY);
    let mut d = Box::new(n8::Derived::ZERO);
    g.header.seat_fields[0] = n8::N as u8;
    g.turn_plan.active = 0;
    g.turn_plan.cursor = cursor;
    let stack = zone::stack(n8::N);
    let mut created_spells = Vec::with_capacity(spells);
    for _ in 0..spells {
        created_spells.push(put(&mut g, &mut d, SPELL, stack));
    }
    for _ in 0..abilities {
        let obj = put(&mut g, &mut d, SPELL, stack);
        g.slots[usize::from(obj.slot)].stack_source = 1;
    }
    (g, d, created_spells)
}

fn put(g: &mut n8::Store, d: &mut n8::Derived, card: u16, to: u8) -> ObjRef {
    let slot = (0..g.slots.len())
        .find(|&i| zone::bit(&g.free, i))
        .expect("free slot");
    let b = next_batch(g).unwrap();
    let ev = Event::zone_move(
        b,
        slot as u32 | (card as u32) << 16,
        pack_dest(to, Pos::Top),
        Cause::Create,
    )
    .with_b(card as u32);
    emit::<Full, dyn FullLog, n8::Store>(g, d, &mut Quiet, &ev, &[]).unwrap()
}

fn zone_len(g: &mut n8::Store, z: u8) -> usize {
    let r = g.regions();
    zone::segment(r.order, r.zones, r.index, z).len()
}

fn run_end_op(g: &mut n8::Store, d: &mut n8::Derived, op: Opcode, staged_cap: usize) {
    let mut x = Box::new(Scratch::ZERO);
    let src = match op {
        Opcode::EndTurn => "END_TURN\nGAIN_LIFE ctx.controller, #9\nRETURN #0",
        Opcode::EndCombat => "END_COMBAT\nGAIN_LIFE ctx.controller, #9\nRETURN #0",
        _ => unreachable!(),
    };
    let mut words = [Op::ZERO; 3];
    let n = assemble(src, &mut words).unwrap();
    let routine = Routine {
        ops: &words[..n],
        consts: &[],
    };
    let mut staged = vec![Event::ZERO; staged_cap];
    let mut payload = [0u16; 16];
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoProgram, &mut *x),
        },
    );
    ex.run::<Full, dyn FullLog, n8::Store, Never>(g, d, &mut Quiet, &mut Never, &routine, 16)
        .expect("end op should flush stack in chunks without staging error");
}

/// CR 725.1b, 725.2b: `END_TURN` and in-combat `END_COMBAT` exile every spell
/// and cease every ability even when the stack exceeds the staging slice size
/// (a small 16-event slice and one of 512 events).
#[test]
fn exile_stack_flushes_past_staging_slice_capacity() {
    for (op, cursor, skip_idx) in [
        (Opcode::EndTurn, id::MAIN1, 0usize),
        (Opcode::EndCombat, id::BEGIN_COMBAT, 1usize),
    ] {
        let (mut g, mut d, spells) = store_with_stack(14, 6, cursor);
        run_end_op(&mut g, &mut d, op, 16);
        let n = n8::N;
        assert_eq!(zone_len(&mut g, zone::stack(n)), 0);
        assert_eq!(zone_len(&mut g, zone::exile(n)), spells.len());
        for s in spells {
            assert_eq!(g.slots[usize::from(s.slot)].zone, zone::exile(n));
        }
        assert_ne!(g.turn_plan.skips[skip_idx] & (1 << 15), 0);
        assert_eq!(g.seats[0].life, 0, "trailing ops must not run");
    }

    // A slice of 512 events exceeded by a 520-object stack.
    let (mut g, mut d, spells) = store_with_stack(520, 0, id::MAIN1);
    run_end_op(&mut g, &mut d, Opcode::EndTurn, 512);
    let n = n8::N;
    assert_eq!(zone_len(&mut g, zone::stack(n)), 0);
    assert_eq!(zone_len(&mut g, zone::exile(n)), spells.len());
    assert_ne!(g.turn_plan.skips[0] & (1 << 15), 0);
    assert_eq!(g.seats[0].life, 0, "trailing ops must not run");
}

/// CR 725.1b, 725.2b: when phase 1 (`replace::Rows`, capacity `MAX_ROWS`) runs,
/// `exile_stack` flushes in chunks capped at `replace::MAX_ROWS` so a stack
/// deeper than `MAX_ROWS` does not fail with `ReplError::Staging`. Only a game of
/// eight seats has so many slots.
#[test]
fn exile_stack_flushes_past_replace_max_rows() {
    let normal_spells = replace::MAX_ROWS + 10;
    for (op, cursor, skip_idx) in [
        (Opcode::EndTurn, id::MAIN1, 0usize),
        (Opcode::EndCombat, id::BEGIN_COMBAT, 1usize),
    ] {
        let (mut g, mut d, spells) = store_with_stack(normal_spells + 1, 0, cursor);
        // Mark the bottom slot as a stranded token (CR 111.8) so `act` takes
        // phase 1 (`Rows` of size `replace::MAX_ROWS`); its move is dropped and
        // the chunk loop must still finish without looping or overflowing.
        g.slots[usize::from(spells[0].slot)].status |= status::TOKEN;
        run_end_op(&mut g, &mut d, op, normal_spells);
        let n = n8::N;
        assert_eq!(zone_len(&mut g, zone::stack(n)), 1);
        assert_eq!(zone_len(&mut g, zone::exile(n)), normal_spells);
        assert_ne!(g.turn_plan.skips[skip_idx] & (1 << 15), 0);
        assert_eq!(g.seats[0].life, 0, "trailing ops must not run");
    }
}
