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
//! Flag (`c`): 0 one seat; 1 every player, 2 every opponent of the controller.
//! A flag poses one APNAP `Choose` for all seats (the seat operand is
//! unused): each seat chooses without seeing a later seat's pick, then every
//! card goes in one batch (CR 101.4, 101.4a); a seat holding no more than `n`
//! cards discards them all without a choice. With 4 beside it the cards are
//! drawn at random and nobody chooses ([`random`], CR 701.9b). Any other flag
//! is an operand error.
//! `DISCARD` of an object keeps its path in `exec.rs`.
//!
//! Cost: none when absent; present, one pass over the discarding hand, and a
//! `Choose` frame when the player must pick.

use gx_prog::op::{Ctx, Instr, Opcode};
use gx_state::event::{EmitStore, Event};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine};
use crate::control::choose::kind;

mod random;

impl Exec<'_> {
    /// Runs `DISCARD` of a seat.
    pub(super) fn discard_step<G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        chance: &mut C,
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
        let flags = Self::imm(c);
        let mode = flags & !random::RANDOM;
        if mode > 2 {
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
        // Engine point (CR 701.9b): wrong, the player is asked for the cards.
        if flags != mode && !gx_state::mutant::on("random-discard-asks") {
            let who = match mode {
                0 => random::Who::One(seat),
                m => random::Who::Each(m == 1),
            };
            return self.discard_random(g, chance, who, n, pc);
        }
        if mode != 0 {
            return self.discard_each(n, mode, pc, op);
        }
        let hand = zone::hand(usize::from(seat));
        let h = {
            let r = g.regions();
            zone::cards_in(r.order, r.zones, r.index, r.slots, hand, r.n)
        };
        let k = if n > h && gx_state::mutant::on("impossible-discard-does-nothing") {
            0
        } else {
            n.min(h)
        };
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
        self.discard_hand(g, seat, pc)
    }

    /// `DISCARD` of each player (`mode` 1) or each opponent (2): the suspension
    /// that asks every seat in turn.
    fn discard_each(&mut self, n: usize, mode: u16, pc: u16, op: Opcode) -> Result<(), ExecError> {
        let bad = ExecError::Operand { pc, op };
        // Each player (1) or each opponent (2): every seat chooses in
        // APNAP order from the active seat, then all discard at once
        // (CR 101.4). A seat holding no more than `n` cards discards
        // them all without a choice. `reg` tells the `Resolve` frame
        // which: 1, or 2 plus the controller (who is left out).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let k = u8::try_from(n.min(255)).map_err(|_| bad)?;
        let reg = if mode == 1 {
            1
        } else {
            2 + self.ctx_of(Ctx::Controller) as u8
        };
        Err(ExecError::Choose {
            pc: pc.wrapping_add(1),
            kind: kind::HAND,
            seat: self.ctx_of(Ctx::Active) as u8,
            min: k,
            max: k,
            reg,
        })
    }

    /// Every card of the seat's hand goes to its graveyard, in order (skipping non-cards, CR 108.2).
    fn discard_hand<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        seat: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        let hand = zone::hand(usize::from(seat));
        // Every card goes: no choice (CR 101.3).
        let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
        let len = {
            let r = g.regions();
            zone::segment(r.order, r.zones, r.index, hand).len()
        };
        for i in 0..len {
            let o = {
                let r = g.regions();
                zone::segment(r.order, r.zones, r.index, hand)
                    .get(i)
                    .and_then(|&sl| {
                        r.slots
                            .get(usize::from(sl))
                            .filter(|s| !zone::no_card(s, r.n))
                            .map(|s| ObjRef {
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
