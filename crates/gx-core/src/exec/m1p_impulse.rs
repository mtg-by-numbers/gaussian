//! `gx-core::exec` `IMPULSE_EXILE` (CR 406.1, 601.2, 305.1, 611.2a, 513.1):
//! exile the top cards of a library, each playable by their player for a
//! window.
//!
//! `IMPULSE_EXILE seat, n, #window`: the top `n` cards of `seat`'s library
//! (all of them when it holds fewer) move to exile (CR 406.1, 401.2), and
//! each gets one `LinkSet` of `marks::link::EXILE_PERMIT` on the card's new
//! object, `seat` the player who may play it, in one batch with the moves
//! (the hideaway pattern: the card's object after the move is the next
//! incarnation of its slot). The window operand is `choose_one | until << 1`
//! (`until` 0 this turn, 1 the end of the seat's next turn, 2 its next end
//! step); the compiler refuses `choose_one`, so the op does too. The row's
//! value is `control::cast::origin::exile_permit::window`.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.
//!
//! Cost: none until the op runs; then one walk of the top `n` cards of one
//! library and two staged rows per card.

use gx_prog::op::Opcode;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::Source;

use super::super::{Exec, ExecError};
use super::At;
use crate::control::cast::origin::exile_permit;
use crate::marks::link::EXILE_PERMIT;

/// The most cards one op exiles (the compiler's own bound).
const MOST: usize = 15;

impl Exec<'_> {
    /// `IMPULSE_EXILE seat, n, #window`.
    pub(super) fn m1p_impulse_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let op: Opcode = ins.op;
        let [a, b, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let (Some(who), Some(n)) = (
            self.val(at.routine, a, pc, op)?,
            self.val(at.routine, b, pc, op)?,
        ) else {
            return Ok(());
        };
        // A counted amount past the op's bound exiles `MOST` cards (left on
        // the issue of the counted-impulse family).
        let n = (n as usize).min(MOST);
        let seat = Self::seat(g, who, pc, op)?;
        let window = Self::imm(c);
        let until = (window >> 1) as u8;
        if window & 1 != 0 || until > 2 {
            return Err(bad);
        }
        self.need_flush(pc)?;
        let mut top = [ObjRef::NONE; MOST];
        let mut k = 0;
        let (turn, active, cursor, exile) = {
            let r = g.regions();
            let lib = zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat)));
            for (&si, to) in lib.iter().zip(top.iter_mut()).take(n) {
                let Some(s) = r.slots.get(usize::from(si)) else {
                    continue;
                };
                *to = ObjRef {
                    slot: si,
                    incarnation: s.incarnation,
                };
                k += 1;
            }
            (
                r.turn_plan.turn_no,
                r.turn_plan.active,
                r.turn_plan.cursor,
                zone::exile(r.n),
            )
        };
        let value = exile_permit::window(until, seat, turn, active, cursor);
        for o in top.iter().take(k) {
            let after = ObjRef {
                slot: o.slot,
                incarnation: zone::next_incarnation(o.incarnation),
            };
            self.stage(
                Event::zone_move(0, o.to_u32(), pack_dest(exile, Pos::Top), Cause::Effect),
                pc,
            )?;
            self.stage(
                Event::new(K::LinkSet, 0)
                    .with_a(after.to_u32())
                    .with_b(u32::from(EXILE_PERMIT) | u32::from(value) << 16),
                pc,
            )?;
        }
        Ok(())
    }
}
