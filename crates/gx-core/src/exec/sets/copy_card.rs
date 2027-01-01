//! `COPY_CARD` (CR 707.12): "copy that card. You may cast the copy", and `COPY_OF_CARD`: the same of
//! a card a delayed trigger kept by its number, wherever that card is now (CR 702.192a).
//!
//! The copies of a card are created in the zone the card is in, owned by the player who makes them
//! (CR 707.12), and take the card's place in the set register, so a `CAST` over the register casts
//! copies and never the cards. A copy is not a card: what counts the cards of a zone passes over
//! it (`status::COPY`), and the next state-based check removes a copy that was not cast (CR
//! 704.5e). Its values are those of the card in that zone (CR 707.2), both faces with them, so it is
//! cast as any face the card has.
//!
//! Cost: none until the op runs; then one created object and one register word for each copy.

use gx_prog::op::Instr;
use gx_state::event::emit::CREATE_COPY;
use gx_state::event::{EmitStore, Event};
use gx_state::free_scan;
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{Buffer, Source};

use crate::exec::{Exec, ExecError, Routine};

impl Exec<'_> {
    /// `COPY_CARD set, times, who` (module doc). A number below 1 makes no copy (CR 107.1b) and
    /// leaves the set empty.
    pub(super) fn copy_card<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, c] = ins.args;
        self.need_flush(pc)?;
        // Engine point (CR 707.12): wrong, no copy is made and the card itself is cast.
        if gx_state::mutant::on("copied-card-is-the-card") {
            return Ok(());
        }
        let (t, reg) = self.set_reg(g, a, pc, op)?;
        let times = self.val(routine, b, pc, op)?.map_or(0, |n| n as i32);
        // Engine point (CR 707.12): wrong, one copy whatever the number.
        let times = times.min(if gx_state::mutant::on("copied-card-once") {
            1
        } else {
            times
        });
        let who = match self.val(routine, c, pc, op)? {
            Some(w) => Self::seat(g, w, pc, op)?,
            None => return self.clear_set::<J, L, G>(g, d, log, Self::imm(a) as u8, pc),
        };
        let mut from = 0;
        while let Some(o) = Self::member_from(g, t, reg, from) {
            let si = ObjRef::from_u32(o).slot as usize;
            from = si + 1;
            let Some(card) = g.regions().slots.get(si).copied() else {
                return Err(ExecError::Operand { pc, op });
            };
            // A copy made by this op stands in the set already.
            if card.status & status::COPY != 0 {
                continue;
            }
            for _ in 0..times {
                self.make_copy::<J, L, G>(g, d, log, (card.card, card.zone, who), reg, pc)?;
            }
            let at = reg + si / 64 * 8;
            let w = Self::word(g, at) & !(1u64 << (si % 64));
            Self::put_word::<J, L, G>(g, d, log, at, w, pc)?;
        }
        Ok(())
    }

    /// `COPY_OF_CARD set, card, who` (module doc). Card number 0 is no card, and makes no copy.
    pub(super) fn copy_of_card<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, c] = ins.args;
        self.need_flush(pc)?;
        let (_, reg) = self.set_reg(g, a, pc, op)?;
        let (Some(card), Some(who)) = (
            self.val(routine, b, pc, op)?.filter(|&n| n != 0),
            self.val(routine, c, pc, op)?,
        ) else {
            return Ok(());
        };
        let card = u16::try_from(card).map_err(|_| ExecError::Operand { pc, op })?;
        let who = Self::seat(g, who, pc, op)?;
        let exile = zone::exile(g.regions().n);
        self.make_copy::<J, L, G>(g, d, log, (card, exile, who), reg, pc)
    }

    /// Makes one copy of the card with number `card` in zone `to`, owned by `who`, and puts it into
    /// the set at `reg` (CR 707.12).
    fn make_copy<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (card, to, who): (u16, u8, u8),
        reg: usize,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let slot = {
            let r = g.regions();
            free_scan::first_set_from(r.free, 0, r.slots.len()).ok_or(ExecError::Staging(pc))?
        };
        let ev = Event::zone_move(
            0,
            slot as u32 | u32::from(card) << 16,
            pack_dest(to, Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(who) << 24)
        .with_flags(CREATE_COPY);
        self.stage(ev, pc)?;
        self.flush::<J, L, G>(g, d, log, pc)?;
        let at = reg + slot / 64 * 8;
        let w = Self::word(g, at) | 1u64 << (slot % 64);
        Self::put_word::<J, L, G>(g, d, log, at, w, pc)
    }
}
