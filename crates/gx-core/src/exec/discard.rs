//! `gx-core::exec` discarding cards as a player's instruction (CR 701.9):
//! `DISCARD seat, n, #flags`.
//!
//! The seat discards `n` cards from its hand. The op reads the hand's size
//! `h` and `k = min(n, h)`:
//!
//! - `k = 0`: nothing happens (CR 701.9a: a player with no cards discards none).
//! - `k = h`: every card is discarded and there is nothing to choose
//!   (CR 101.3: as much as possible): one `ZoneMove` of cause `Discard` per
//!   card is staged, and the run emits them as one batch after the op (or the
//!   open batch's).
//! - otherwise the discarding player chooses exactly `k` cards (CR 701.9b):
//!   the op stops the run with [`ExecError::Choose`] of kind `HAND` for the
//!   seat at the op after it. The `Resolve` frame suspends
//!   (`exec::choice::resolve`) and a `HAND` `Choose` frame above it poses the
//!   choice; the picks are delivered as one batch of `Discard` moves
//!   (`control::choose`, `pick_row`), and the routine runs on.
//!
//! Flag bits (`c`): none yet; a nonzero flag is an operand error (the random
//! discard of CR 701.9b is not built: it needs the chance source at this op).
//! `DISCARD` of an object keeps its path in `exec.rs`.
//!
//! Cost: none when absent; present, one pass over the discarding hand, and a
//! `Choose` frame when the player must pick.

use gx_prog::op::Instr;
use gx_state::event::{EmitStore, Event};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine};
use crate::control::choose::kind;

impl Exec<'_> {
    /// Runs `DISCARD` of a seat.
    pub(super) fn discard_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let _ = d;
        let op = ins.op;
        let [a, b, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        if Self::imm(c) != 0 {
            return Err(bad);
        }
        let Some(s) = self.val(routine, a, pc, op)? else {
            return Ok(());
        };
        let seat = Self::seat(g, s, pc, op)?;
        // CR 107.1b: a negative count discards nothing.
        let n = match self.val(routine, b, pc, op)? {
            Some(n) if (n as i32) > 0 => n as usize,
            _ => return Ok(()),
        };
        let hand = zone::hand(usize::from(seat));
        let h = {
            let r = g.regions();
            zone::segment(r.order, r.zones, r.index, hand).len()
        };
        let k = n.min(h);
        if k == 0 {
            return Ok(());
        }
        if k < h {
            // A suspension inside an open batch would split it (D4).
            if self.open {
                return Err(ExecError::BatchNested(pc));
            }
            let k = u8::try_from(k).map_err(|_| bad)?;
            return Err(ExecError::Choose {
                pc: pc.wrapping_add(1),
                kind: kind::HAND,
                seat,
                min: k,
                max: k,
                reg: 0,
            });
        }
        // Every card goes: no choice (CR 101.3).
        let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
        for i in 0..h {
            let o = {
                let r = g.regions();
                zone::segment(r.order, r.zones, r.index, hand)
                    .get(i)
                    .and_then(|&sl| {
                        r.slots.get(usize::from(sl)).map(|s| ObjRef {
                            slot: sl,
                            incarnation: s.incarnation,
                        })
                    })
            };
            if let Some(o) = o {
                self.stage(Event::zone_move(0, o.to_u32(), to, Cause::Discard), pc)?;
            }
        }
        Ok(())
    }
}
