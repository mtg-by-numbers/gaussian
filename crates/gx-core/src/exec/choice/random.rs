//! `gx-core::exec::choice::random`: `CHOOSE_RANDOM dst, filter, seat`, a card
//! picked at random from a hand (CR 608.2c, 701.20).
//!
//! Design: [03 "Randomness"](../../../../../docs/hld/03-events-journal.md#randomness)
//! and the op catalogue in [02](../../../../../docs/hld/02-ir-program-filters.md).
//!
//! The candidates are the cards in `seat`'s hand that pass `filter` (the
//! routine's constant pool, as `TEST` reads it), in canonical zone order.
//! With `n` of them, one draw in `0..n` (`Purpose::Pick`) comes from the
//! game's chance source (the store's seeded generator through `StoreRng`)
//! and is staged as one `Chance` row, so a replay, an undo and a fork give the
//! same pick; `dst` gets the picked card. Nobody chooses, so nothing
//! suspends. With no candidate (an empty hand) nothing is drawn and `dst`
//! goes dead (CR 608.2b), as it does when the seat operand is dead (an
//! illegal target).
//!
//! With the mode `SEATS` the word holds a mask of players in place of a hand's seat: one of
//! those still in the game is picked and `dst` gets the seat.
//!
//! With the mode `AMONG` in the seat word the picks are among the members of a set register
//! (`choice::random_among`).
//!
//! Cost: none when absent (only this op routes here); present, two passes over
//! the hand (a filter test a card each) and one draw.

use gx_prog::filter as pf;
use gx_prog::op::{Arg, Ctx, Opcode, choose_hand};
use gx_state::event::{EmitStore, Event, Purpose};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::derive::{Buffer, Source};

use super::super::route::At;
use super::super::{Exec, ExecError};

impl Exec<'_> {
    /// Runs `CHOOSE_RANDOM` (module docs).
    pub(in crate::exec) fn choose_random_step<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let &At { routine, ins, pc } = at;
        let op = ins.op;
        let [a, b, c] = ins.args;
        // A dead seat operand (an illegal target): nothing to pick from.
        let Some(s) = self.val(routine, c, pc, op)? else {
            self.kill(a);
            return Ok(());
        };
        if let (mask, _, _, choose_hand::SEATS) = choose_hand::unpack(s) {
            return self.random_seat(g, chance, a, mask, pc);
        }
        if let (seat, _, n, choose_hand::AMONG) = choose_hand::unpack(s) {
            let Arg::Reg(reg) = a else {
                return Err(ExecError::Operand { pc, op });
            };
            return self.random_among::<J, L, G, C>(g, d, (log, chance), (reg, seat, n), pc);
        }
        let f = routine
            .consts
            .get(usize::from(Self::imm(b))..)
            .and_then(pf::Filter::decode)
            .ok_or(ExecError::Operand { pc, op })?;
        let seat = Self::seat(g, s, pc, op)?;
        let n = self.hand_pick(g, d, &f, seat, u32::MAX, pc)?.0;
        if n == 0 {
            self.kill(a);
            return Ok(());
        }
        let (x, next) = self.chance(g, chance, Purpose::Pick, n, pc)?;
        let ev = Event::chance(0, Purpose::Pick, n, x, C::FLAG).with_seat(seat);
        self.stage(ev, pc)?;
        self.commit(0, next);
        match self.hand_pick(g, d, &f, seat, x, pc)?.1 {
            Some(o) => self.set(a, o),
            None => {
                return Err(ExecError::Operand {
                    pc,
                    op: Opcode::ChooseRandom,
                });
            }
        }
        Ok(())
    }

    /// One of the seats of `mask` still in the game goes into `dst`, dead with none
    /// left (CR 800.4a). One left is certain and draws nothing.
    fn random_seat<G: EmitStore + Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        chance: &mut C,
        dst: Arg,
        mask: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        let mut left = Self::playing(g) & mask;
        let n = left.count_ones();
        if n == 0 {
            self.kill(dst);
            return Ok(());
        }
        if n > 1 {
            let (x, next) = self.chance(g, chance, Purpose::Pick, n, pc)?;
            let me = self.ctx_of(Ctx::Controller) as u8;
            let row = Event::chance(0, Purpose::Pick, n, x, C::FLAG).with_seat(me);
            self.stage(row, pc)?;
            self.commit(0, next);
            // Engine point (CR 608.2d): wrong, the first is taken, whatever was drawn.
            let x = if gx_state::mutant::on("random-seat-takes-first") {
                0
            } else {
                x
            };
            for _ in 0..x {
                left &= left - 1;
            }
        }
        self.set(dst, left.trailing_zeros());
        Ok(())
    }

    /// One pass over `seat`'s hand in zone order: the count of cards passing
    /// `f`, and the one at index `want` among them (if any).
    fn hand_pick<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        f: &pf::Filter,
        seat: u8,
        want: u32,
        pc: u16,
    ) -> Result<(u32, Option<u32>), ExecError>
    where
        G::Derived: Buffer,
    {
        let (mut n, mut hit) = (0u32, None);
        let mut i = 0;
        loop {
            let o = {
                let r = g.regions();
                let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
                let Some(&si) = hand.get(i) else { break };
                let Some(slot) = r.slots.get(usize::from(si)) else {
                    break;
                };
                (!zone::no_card(slot, r.n)).then(|| {
                    ObjRef {
                        slot: si,
                        incarnation: slot.incarnation,
                    }
                    .to_u32()
                })
            };
            i += 1;
            if let Some(o) = o
                && self.passes(g, d, f, o, pc)?
            {
                if n == want {
                    hit = Some(o);
                }
                n += 1;
            }
        }
        Ok((n, hit))
    }
}
