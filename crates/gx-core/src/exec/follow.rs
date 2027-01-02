//! `gx-core::exec::follow`: register object-following helpers (CR 400.7).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md)
//! and [03-events-journal.md](../../../docs/hld/03-events-journal.md) (D4).

use gx_prog::op::{
    Arg, Ctx, FOLLOW_SOURCE_EXILE, FOLLOW_SOURCE_GRAVE, FOLLOW_SUBJECT, Instr, Opcode,
};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine, SEAT_LIMIT, position, zone_code};

/// Bit 30 of [`Exec::aux`]: `BATCH_CLOSE` recorded predicted-creation registers
/// in bits 16..=23 ([`UNMADE_SHIFT`]) before flushing. Free at `BATCH_CLOSE`:
/// `create_token` uses the low 16 bits only while its own flush is suspended,
/// `COPY_HAS_TARGETS` is bit 31, and the `Resolve` frame's Siege protector
/// seat uses only the low byte.
const UNMADE_TAG: u32 = 1 << 30;
const UNMADE_SHIFT: u32 = 16;
const UNMADE_MASK: u32 = UNMADE_TAG | (0xFF << UNMADE_SHIFT);

impl Exec<'_> {
    /// `FOLLOW dst, subject, other` (CR 400.7, 400.7e, 713.8c): the object the
    /// resolving trigger's event subject (`FOLLOW_SUBJECT`) or ability source
    /// (`FOLLOW_SOURCE_GRAVE`, `FOLLOW_SOURCE_EXILE`) became while that exact
    /// object is in its public zone, else a dead register. The third operand is
    /// about a melded or merged permanent that left as several cards: a register takes the
    /// second card (`r0` asks for nothing), and an immediate pc is where the
    /// routine goes on when two cards are still there. When the first card has
    /// moved on, the second card takes its place in `dst`.
    ///
    /// With a register as the subject, `dst` takes the card behind the one it names and the routine goes
    /// on at the immediate pc, while there is one (CR 731.3c).
    pub(super) fn follow_step<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let [dst, subject, other] = ins.args;
        if let (Arg::Reg(r), Arg::Imm(head)) = (subject, other) {
            let held = self.regs.dead & (1 << r) == 0;
            let card = self.regs.r.get(usize::from(r)).copied().filter(|_| held);
            let next = card.map_or(0, |c| crate::act::lki::pile_next(g, c));
            if next != 0 {
                self.set(dst, next);
                self.pc = head;
            }
            return Ok(());
        }
        let need_other = other != Arg::Reg(0);
        let (first, second) = match subject {
            FOLLOW_SUBJECT => crate::act::lki::event_subject_became_pair(g, need_other),
            FOLLOW_SOURCE_GRAVE => crate::act::lki::source_became_in(
                g,
                self.ctx_of(Ctx::Source),
                zone::ZoneKind::Graveyard,
                need_other,
            ),
            FOLLOW_SOURCE_EXILE => crate::act::lki::source_became_in(
                g,
                self.ctx_of(Ctx::Source),
                zone::ZoneKind::Exile,
                need_other,
            ),
            _ => return Err(ExecError::Operand { pc, op: ins.op }),
        };
        if let Arg::Imm(both) = other {
            if first != 0 && second != 0 {
                self.pc = both;
                return Ok(());
            }
            let one = if first != 0 { first } else { second };
            self.set_or_dead(dst, one);
            return Ok(());
        }
        let (one, two) = if first == 0 {
            (second, 0)
        } else {
            (first, second)
        };
        self.set_or_dead(dst, one);
        if need_other {
            self.set_or_dead(other, two);
        }
        Ok(())
    }

    /// Writes object `o` to register `dst`, which 0 leaves dead.
    fn set_or_dead(&mut self, dst: Arg, o: u32) {
        match (o, dst) {
            (0, Arg::Reg(r)) => self.regs.dead |= 1 << r,
            (0, _) => {}
            (o, dst) => self.set(dst, o),
        }
    }

    pub(super) fn stage(&mut self, ev: Event, pc: u16) -> Result<(), ExecError> {
        let row = self
            .work
            .staged
            .get_mut(self.staged)
            .ok_or(ExecError::Staging(pc))?;
        *row = ev;
        self.staged += 1;
        Ok(())
    }

    /// Emits the staged rows as one event batch (D4 phase 3) and clears them.
    pub(super) fn flush<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.flush_by::<J, L, G>(g, d, log, pc, None, &mut crate::act::observe::NoObserve)
    }

    /// [`Exec::flush`] drawing a library-joining replacement's shuffle from `chance`.
    pub(super) fn flush_via<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: gx_state::rng::ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let via = crate::act::shuffle::Via::new(chance);
        self.flush_by::<J, L, G>(
            g,
            d,
            log,
            pc,
            Some(&via),
            &mut crate::act::observe::NoObserve,
        )
    }

    /// [`Exec::flush`] with a chance source and observer.
    pub(super) fn flush_by<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        pc: u16,
        shuf: Option<&dyn crate::act::shuffle::ShuffleSource>,
        obs: &mut dyn crate::act::observe::Observe,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.create_floor = 0;
        if self.arriving.kind != 0 {
            self.mark_arrivals(g);
        }
        let no_abilities = core::mem::take(&mut self.arrival_no_abilities);
        let goes_on = self.goes_on.take();
        if self.staged == 0 {
            return Ok(());
        }
        let n = self.staged;
        self.staged = 0;
        // This batch is the op's next one, emitted or suspended: either way
        // a restart must not stage it again (W4-7).
        self.iter = self.iter.saturating_add(1);
        let n = match core::mem::take(&mut self.tied) {
            true => (self.drop_tied(g, d, n)).map_err(|e| ExecError::Act { pc, err: e.into() })?,
            false => n,
        };
        let payload = self.work.payload.get(..self.payload).unwrap_or(&[]);
        self.payload = 0;
        // The batch's draws are folded into the header generator now, or the
        // batch failed and they never happened: either way the store's
        // generator is the one to draw from next (F2).
        self.rng = None;
        let rows = self.work.staged.get(..n).unwrap_or(&[]);
        let p = crate::act::Proposal {
            events: rows,
            own: &[],
            payload,
        };
        let pcx = &mut self.work.derive;
        match crate::act::act_shuffled_with::<J, L, G, _>(
            g,
            d,
            log,
            pcx,
            (p, shuf, no_abilities, goes_on),
            obs,
        ) {
            Ok(crate::act::Acted::Done { result, .. }) => self.result = result,
            Ok(crate::act::Acted::Suspended { frame, result, .. }) => {
                self.result = result;
                return Err(ExecError::Suspended { pc, frame });
            }
            Err(crate::act::ActError::Emit { row, err }) => {
                return Err(ExecError::Emit { pc, row, err });
            }
            Err(err) => return Err(ExecError::Act { pc, err }),
        }
        self.batches += 1;
        Ok(())
    }

    /// Runs `routine` from pc 0, with registers `regs` and context `ctx`, into
    /// a batch held open across runs (CR 610.3d: the one-shot effects one
    /// event creates happen together): its events stay staged for the next
    /// run, and [`Exec::flush_held`] emits them all as one batch (D4). A
    /// routine that closes the held batch itself, or opens one of its own
    /// (`BatchNested`), or needs a flush (`NeedsFlush`), is refused.
    pub(crate) fn run_held<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        (g, d, log, chance): (&mut G, &mut G::Derived, &mut L, &mut C),
        routine: &Routine<'_>,
        ctx: super::Context,
        budget: u32,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.regs = super::Regs::ZERO;
        self.ctx = ctx;
        (self.pc, self.iter, self.aux) = (0, 0, 0);
        self.open = true;
        match self.run::<J, L, G, C>(g, d, log, chance, routine, budget) {
            Err(ExecError::BatchOpenAtEnd) if self.open => Ok(()),
            Ok(_) => Err(ExecError::BatchNotOpen(self.pc)),
            Err(e) => Err(e),
        }
    }

    /// Emits the batch [`Exec::run_held`] held open, as one batch (D4).
    pub(crate) fn flush_held<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.open = false;
        self.flush::<J, L, G>(g, d, log, self.pc)
    }

    /// Whether the game has already ended (CR 104.1; header `flags.game_over`).
    #[inline(always)]
    pub(super) fn game_over<G: EmitStore + ?Sized>(g: &mut G) -> bool {
        g.regions()
            .header
            .seat_fields
            .get(super::FLAGS_AT)
            .is_some_and(|&f| f & gx_state::event::verify::GAME_OVER != 0)
    }

    pub(super) fn need_flush(&self, pc: u16) -> Result<(), ExecError> {
        if self.open {
            Err(ExecError::NeedsFlush(pc))
        } else {
            Ok(())
        }
    }

    /// Points register `a`, holding `v`, at its slot's object now: a zone
    /// move the `Replace` frame finished left a new incarnation (CR 400.7).
    pub(super) fn follow<G: EmitStore + ?Sized>(&mut self, g: &mut G, a: Arg, v: u32) {
        if v < SEAT_LIMIT {
            return;
        }
        let o = ObjRef::from_u32(v);
        let now = g
            .regions()
            .slots
            .get(o.slot as usize)
            .map(|s| s.incarnation);
        if let Some(now) = now.filter(|&n| n != o.incarnation) {
            let new = ObjRef {
                slot: o.slot,
                incarnation: now,
            };
            self.set(a, new.to_u32());
        }
    }

    /// W3-11: a zone op whose object operand is a register leaves the new
    /// object there (CR 400.7). Outside a batch the move is emitted now and
    /// the slot read back, so a replaced or refused move leaves the register
    /// alone; inside one, the new object is the slot's next incarnation.
    pub(super) fn moved<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        a: Arg,
        obj: ObjRef,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.moved_by::<J, L, G>(g, d, log, (a, obj), (pc, None))
    }

    /// [`Exec::moved`] drawing a library-joining replacement's shuffle from `chance`.
    pub(super) fn moved_via<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (a, obj): (Arg, ObjRef),
        (pc, chance): (u16, &mut C),
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let via = crate::act::shuffle::Via::new(chance);
        self.moved_by::<J, L, G>(g, d, log, (a, obj), (pc, Some(&via)))
    }

    fn moved_by<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (a, obj): (Arg, ObjRef),
        (pc, shuf): (u16, Option<&dyn crate::act::shuffle::ShuffleSource>),
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let Arg::Reg(_) = a else {
            return Ok(());
        };
        let now = if self.open {
            zone::next_incarnation(obj.incarnation)
        } else {
            self.flush_by::<J, L, G>(g, d, log, pc, shuf, &mut crate::act::observe::NoObserve)?;
            let slot = obj.slot as usize;
            g.regions()
                .slots
                .get(slot)
                .map_or(obj.incarnation, |s| s.incarnation)
        };
        if now != obj.incarnation {
            let new = ObjRef {
                slot: obj.slot,
                incarnation: now,
            };
            self.set(a, new.to_u32());
        }
        Ok(())
    }

    /// Before `BATCH_CLOSE` flushes, marks in [`Exec::aux`] every live register
    /// holding the predicted `ObjRef` (free slot + next incarnation) of a
    /// staged `Cause::Create` `ZoneMove` row (CR 111.1, 400.7).
    pub(super) fn unmade_watch<G: EmitStore + ?Sized>(&mut self, g: &mut G) {
        let rows = self.work.staged.get(..self.staged).unwrap_or(&[]);
        let slots = g.regions().slots;
        let mut mask = 0u8;
        for e in rows {
            if e.event_kind() != Some(K::ZoneMove) || e.cause != Cause::Create as u8 {
                continue;
            }
            let slot = (e.a & 0xFFFF) as u16;
            let Some(s) = slots.get(usize::from(slot)) else {
                continue;
            };
            let want = ObjRef {
                slot,
                incarnation: zone::next_incarnation(s.incarnation),
            }
            .to_u32();
            for (i, &v) in self.regs.r.iter().enumerate() {
                if self.regs.dead & (1u8 << i) == 0 && v >= SEAT_LIMIT && v == want {
                    mask |= 1u8 << i;
                }
            }
        }
        if mask != 0 {
            self.aux &= !UNMADE_MASK;
            self.aux |= UNMADE_TAG | (u32::from(mask) << UNMADE_SHIFT);
        }
    }

    /// After `BATCH_CLOSE` finishes (either immediately or on `restart` after a
    /// `Replace` frame), kills every watched register whose predicted slot is
    /// still free in the store (CR 111.1, 400.7, 608.2b), then clears the
    /// watch bits in [`Exec::aux`].
    pub(super) fn unmade_settle<G: EmitStore + ?Sized>(&mut self, g: &mut G) {
        if self.aux & UNMADE_TAG == 0 {
            return;
        }
        let mask = ((self.aux >> UNMADE_SHIFT) & 0xFF) as u8;
        let r = g.regions();
        for (i, &v) in self.regs.r.iter().enumerate() {
            if mask & (1u8 << i) == 0 {
                continue;
            }
            let slot = usize::from(ObjRef::from_u32(v).slot);
            if zone::bit(r.free, slot) {
                self.regs.dead |= 1u8 << i;
            }
        }
        self.aux &= !UNMADE_MASK;
    }

    /// Restarts the op at `pc` after a suspension, past the `self.iter`
    /// batches it already emitted (D4, audit W4-7; `DRAW`
    /// restarts through `step`, which continues its draws): a shuffle-in
    /// shuffles, a zone op leaves the new object in its register (the
    /// `Replace` frame's result, 400.7), and every other op, a single batch,
    /// is done.
    pub(super) fn restart<G: EmitStore + ?Sized, C: ChanceSource>(
        &mut self,
        g: &mut G,
        chance: &mut C,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<Option<u32>, ExecError> {
        let [a, b, _] = ins.args;
        match ins.op {
            Opcode::Move
            | Opcode::Destroy
            | Opcode::DestroyNoRegen
            | Opcode::Sacrifice
            | Opcode::Exile
            | Opcode::Discard
            | Opcode::Counter
            | Opcode::PutOntoBattlefield
            | Opcode::PutAttached => {
                if let (Arg::Reg(_), Some(v)) = (a, self.val(routine, a, pc, ins.op)?) {
                    self.follow(g, a, v);
                }
                let zop = Self::imm(b);
                let shuffle_in = ins.op == Opcode::Move
                    && zop as u8 == zone_code::LIBRARY
                    && (zop >> 8) as u8 == position::SHUFFLED_IN;
                if shuffle_in && self.iter == 1 {
                    // The move is done; its library is shuffled next (401.3).
                    let v = self
                        .val(routine, a, pc, ins.op)?
                        .filter(|&v| v >= SEAT_LIMIT);
                    let slot = v.map(|v| ObjRef::from_u32(v).slot as usize);
                    let owner = slot.and_then(|si| g.regions().slots.get(si).map(|s| s.owner()));
                    if let Some(seat) = owner {
                        self.shuffle(g, chance, seat, pc)?;
                    }
                }
            }
            // A token creation or stack copy the `Replace` frame finished
            // (CR 111.1, 400.7, 707.10, 707.10c, 616.1; `faces::restart_copy`).
            Opcode::CreateToken
            | Opcode::CreateTokenCopy
            | Opcode::CreateTokenCopyTapped
            | Opcode::CopyStackObject
            | Opcode::CopyStackObjectSame
            | Opcode::CopyStackObjectTo
            | Opcode::CopyStackObjectFor
                if self.aux != 0 =>
            {
                return self.restart_copy(g, a, pc);
            }
            Opcode::CreateTokenCopyExcept | Opcode::CopyStackObjectExcept if self.aux != 0 => {
                let dst = Arg::Reg(gx_prog::copy::op_reg(Self::imm(a)));
                return self.restart_copy(g, dst, pc);
            }
            Opcode::CreateTokenSized if self.aux != 0 => {
                let dst = Arg::Reg(gx_prog::copy::sized_dst(Self::imm(a)));
                return self.restart_copy(g, dst, pc);
            }
            Opcode::BatchClose => self.unmade_settle(g),
            _ => {}
        }
        Ok(None)
    }
}
