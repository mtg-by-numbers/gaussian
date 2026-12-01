//! `gx-core::exec` PHASE_OUT, PHASE_ALL, DESIGNATE, UNDESIGNATE (CR 702.26,
//! 726, 727, 702.131): the status lane's family.
//!
//! - `PHASE_OUT obj`: the battlefield permanent phases out, and every Aura,
//!   Equipment and Fortification attached to it phases out with it, at the
//!   same time (702.26b, 702.26g). A permanent already phased out, or not on
//!   the battlefield, does nothing.
//! - `PHASE_ALL seat`: every phased-in permanent the seat controls phases
//!   out, with what is attached to them, in one batch (702.26b).
//! - `DESIGNATE who, id, value`: the seat gets the designation `id`
//!   (`gx_state::event::designation`). The monarch and the initiative are
//!   held by one seat at a time: taking one ends the other holder's
//!   (726.3, 727.3). A seat that already has the city's blessing (702.131c),
//!   or one that already has the designation, changes nothing. Taking the
//!   initiative again is not a second designation (727.5).
//! - `UNDESIGNATE who, id`: the seat loses it.
//!
//! An object operand for `DESIGNATE`/`UNDESIGNATE` (goaded, suspected: the
//! store has no byte for them) ends the routine [`ExecError::Unsupported`].
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is
//! `route` and `super::super` is `exec`.
//!
//! Cost: none unless one of these ops runs; each is one pass over a
//! battlefield or a seat row and one staged event per change.

use gx_prog::op::Opcode;
use gx_state::event::emit::attached_to;
use gx_state::event::{EmitStore, Event, EventKind as K, designation};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, status};
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, SEAT_LIMIT, live};
use super::At;

impl Exec<'_> {
    /// Runs one of PHASE_OUT, PHASE_ALL, DESIGNATE, UNDESIGNATE (CR 702.26, 726, 727).
    pub(super) fn status_step<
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
        // `J` is the journal the lane's `emit` calls name.
        let _ = (d, log, chance, core::marker::PhantomData::<J>);
        let (op, pc) = (at.ins.op, at.pc);
        let [a, b, c] = at.ins.args;
        // A dead operand skips the op (CR 608.2b).
        let Some(x) = self.val(at.routine, a, pc, op)? else {
            return Ok(());
        };
        match op {
            Opcode::PhaseOut => {
                if let Some(si) = live(g, x) {
                    self.phase_out(g, si, pc)?;
                }
                Ok(())
            }
            Opcode::PhaseAll => {
                let s = Self::seat(g, x, pc, op)?;
                self.phase_all(g, s, pc)
            }
            _ => {
                let id = Self::imm(b);
                let Some(v) = self.val(at.routine, c, pc, op)? else {
                    return Ok(());
                };
                if id > 0xff || v > 0xffff {
                    return Err(ExecError::Operand { pc, op });
                }
                if x >= SEAT_LIMIT {
                    return Err(ExecError::Unsupported(op));
                }
                let s = Self::seat(g, x, pc, op)?;
                self.designate(g, s, id as u8, v, op == Opcode::Designate, pc)
            }
        }
    }

    /// Whether the batch already holds an event of `kind` for `obj`.
    fn staged_for(&self, kind: K, obj: u32) -> bool {
        self.work
            .staged
            .get(..self.staged)
            .is_some_and(|rows| rows.iter().any(|e| e.kind == kind as u8 && e.a == obj))
    }

    /// Stages `PhaseOut` for the object in slot `si` if it is a phased-in
    /// permanent not yet staged. Returns whether it staged one.
    fn phase_one<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        si: usize,
        pc: u16,
    ) -> Result<(), ExecError> {
        let r = g.regions();
        let n = r.n;
        let Some(s) = r.slots.get(si) else {
            return Ok(());
        };
        if s.zone != zone::battlefield(n) || s.status & status::PHASED_OUT != 0 {
            return Ok(());
        }
        let obj = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32();
        if !self.staged_for(K::PhaseOut, obj) {
            self.stage(Event::new(K::PhaseOut, 0).with_a(obj), pc)?;
        }
        Ok(())
    }

    /// CR 702.26b, 702.26g: `si` phases out, and what is attached to it.
    fn phase_out<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        si: usize,
        pc: u16,
    ) -> Result<(), ExecError> {
        self.phase_one(g, si, pc)?;
        let mut at = [0usize; 16];
        let mut k = 0;
        {
            let r = g.regions();
            let on = r
                .slots
                .get(si)
                .is_some_and(|s| s.zone == zone::battlefield(r.n));
            if !on {
                return Ok(());
            }
            for x in attached_to(r.slots, si) {
                if let Some(slot) = at.get_mut(k) {
                    *slot = x;
                    k += 1;
                }
            }
        }
        for x in at.iter().take(k) {
            self.phase_one(g, *x, pc)?;
        }
        Ok(())
    }

    /// `PHASE_ALL seat`: everything the seat controls phases out.
    fn phase_all<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        seat: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        let bf = zone::battlefield(g.regions().n);
        let mut i = 0;
        loop {
            let si = {
                let r = g.regions();
                match zone::segment(r.order, r.zones, r.index, bf).get(i) {
                    Some(&si) => usize::from(si),
                    None => break,
                }
            };
            i += 1;
            let mine = g
                .regions()
                .slots
                .get(si)
                .is_some_and(|s| s.controller() == seat);
            if mine {
                self.phase_out(g, si, pc)?;
            }
        }
        Ok(())
    }

    /// `DESIGNATE`/`UNDESIGNATE` of `id` on `seat` (CR 726.3, 727.3, 702.131c).
    fn designate<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        seat: u8,
        id: u8,
        value: u32,
        on: bool,
        pc: u16,
    ) -> Result<(), ExecError> {
        if id >= 8 {
            return Err(ExecError::Unsupported(if on {
                Opcode::Designate
            } else {
                Opcode::Undesignate
            }));
        }
        let n = g.regions().n.min(8);
        let has = |g: &mut G, s: usize| {
            g.regions()
                .seats
                .get(s)
                .is_some_and(|x| x.designations & (1 << id) != 0)
        };
        let kind = if on { K::Designate } else { K::Undesignate };
        let word = u32::from(id) | value << 8;
        // A seat that takes the initiative it holds emits the event again:
        // the trigger on a player taking it triggers (CR 727.5).
        let again = on && id == designation::INITIATIVE;
        if has(g, usize::from(seat)) == on && !again {
            return Ok(());
        }
        // One holder at a time: the others lose it as this seat takes it.
        if on && matches!(id, designation::MONARCH | designation::INITIATIVE) {
            for s in 0..n {
                if s != usize::from(seat) && has(g, s) {
                    let ev = Event::new(K::Undesignate, 0)
                        .with_seat(s as u8)
                        .with_c(word);
                    self.stage(ev, pc)?;
                }
            }
        }
        self.stage(Event::new(kind, 0).with_seat(seat).with_c(word), pc)
    }
}
