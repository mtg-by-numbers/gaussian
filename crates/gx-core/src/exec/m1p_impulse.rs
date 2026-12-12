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
//! `until` 3 holds the permission while the card stays in exile, in its own mark
//! `marks::link::EXILE_HELD` (CR 611.2a, 400.7); bit 3 cast only, bit 4 mana of
//! any type (CR 609.4b), bit 5 the controller plays, not the library's owner
//! (CR 108.3), bits 6 to 10 the program's watch plus one the permission is
//! conditional on (0 none, #4402: `exile_permit::held_value`). Bits 3, 4 and 6
//! to 10 with another window, a watch past the most a program holds, or any higher
//! bit, fail.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.
//!
//! Cost: none until the op runs; then one walk of the top `n` cards of one
//! library and two staged rows per card.

use gx_prog::op::{Ctx, Opcode};
use gx_prog::spell::tally::MAX_WATCHES;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::Source;

use super::super::{Exec, ExecError};
use super::At;
use crate::control::cast::origin::exile_permit;
use crate::marks::link::{EXILE_HELD, EXILE_PERMIT};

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
        let n = n as usize;
        let seat = Self::seat(g, who, pc, op)?;
        let window = Self::imm(c);
        let until = (window >> 1 & 3) as u8;
        let held = until == 3;
        let watch = (window >> 6 & 0x1F) as u8;
        if window & 1 != 0
            || window >> 11 != 0
            || (!held && (window & 0b1_1000 != 0 || watch != 0))
            || usize::from(watch) > MAX_WATCHES
        {
            return Err(bad);
        }
        // The wrong engine (`held-permit-for-the-owner`) gives it to the owner.
        let player = if window & 1 << 5 != 0 && !gx_state::mutant::on("held-permit-for-the-owner") {
            Self::seat(g, self.ctx_of(Ctx::Controller), pc, op)?
        } else {
            seat
        };
        self.need_flush(pc)?;
        // One walk of the library's top `n` cards stages their moves and marks
        // as it goes; the batch's staging holds two rows a card, and an amount
        // past that fails by name (`ExecError::Staging`), never exiling fewer.
        let r = g.regions();
        let (turn, active, cursor, exile) = (
            r.turn_plan.turn_no,
            r.turn_plan.active,
            r.turn_plan.cursor,
            zone::exile(r.n),
        );
        let (id, value) = if held {
            (
                EXILE_HELD,
                exile_permit::held_value(
                    player,
                    (window & 1 << 3 != 0, window & 1 << 4 != 0),
                    watch,
                ),
            )
        } else {
            (
                EXILE_PERMIT,
                exile_permit::window(until, player, turn, active, cursor),
            )
        };
        let lib = zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat)));
        for &si in lib.iter().take(n) {
            let Some(s) = r.slots.get(usize::from(si)) else {
                continue;
            };
            let o = ObjRef {
                slot: si,
                incarnation: s.incarnation,
            };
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
                    .with_b(u32::from(id) | u32::from(value) << 16),
                pc,
            )?;
        }
        Ok(())
    }
}
