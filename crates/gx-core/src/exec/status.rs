//! `gx-core::exec` PHASE_OUT, PHASE_IN, PHASE_ALL, DESIGNATE, UNDESIGNATE
//! (CR 702.26, 726, 727, 702.131): the status lane's family.
//!
//! - `PHASE_OUT obj`: the battlefield permanent phases out, and every Aura,
//!   Equipment and Fortification attached to it, or to one of those, phases
//!   out with it, at the same time (702.26b, 702.26g), marked with the
//!   `phased_indirect` fact (`gx_state::facts`, D-ARCH1). A permanent already phased out, or not on
//!   the battlefield, does nothing, and one that phased out on its own is left
//!   unmarked: it does not wait for its host (702.26a).
//! - `PHASE_IN obj`: the phased-out battlefield permanent phases in, and every
//!   attachment whose `phased_indirect` bit is set phases in with it unless
//!   waiting on its own "until" event (702.26b, 702.26g, 610.4a); its own bit
//!   goes with the phase-in. A permanent already phased in, or not on the
//!   battlefield, does nothing.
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
//! An object operand for `DESIGNATE`/`UNDESIGNATE` names an object
//! designation: `OBJ_EXERT` the exerted bitmask (701.43a), `OBJ_SKIP_UNTAP`
//! the controller-following next-untap lock (502.3, 611.2a), `OBJ_SKIP_YOUR_UNTAP`
//! the same lock for the untap step of the seat in `value` (109.5), `OBJ_MONSTROUS`
//! the monstrous flag of the object's facts word (701.37b, D-ARCH1), or, for
//! `UNDESIGNATE`, `OBJ_SUSPECT` the end of suspect (701.60a), and
//! `OBJ_RENOWNED` the renowned flag likewise (702.112b), and `DESIGNATE_LEAVES_EXILED`
//! the flag that makes every move off the battlefield an exile (614.1a). The codes of
//! `gx_prog::enter::ENTERS_WITH` give a spell counters it enters with (614.1c). Any other id
//! (goaded, detained: nothing stores them) ends the routine
//! [`ExecError::Unsupported`].
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is
//! `route` and `super::super` is `exec`.
//!
//! Cost: none unless one of these ops runs; each is one pass over a
//! battlefield or a seat row and one staged event per change.

use gx_prog::enter::DESIGNATE_LEAVES_EXILED;
use gx_prog::op::{Arg, Ctx, Opcode};
use gx_prog::player_rule::kind::CANT_BECOME_MONARCH;
use gx_state::event::emit::act_kind;
use gx_state::event::{EmitStore, Event, EventKind as K, designation};
use gx_state::facts;
use gx_state::free_scan;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, SEAT_LIMIT, amount, each, live, live_existing};
use super::At;
use crate::control::combat::require::{
    EXERT_LINK, OBJ_CONNIVED, OBJ_CREWED, OBJ_EXERT, OBJ_MONSTROUS, OBJ_PREPARED, OBJ_RENOWNED,
    OBJ_SADDLED, OBJ_SKIP_UNTAP, OBJ_SKIP_YOUR_UNTAP, OBJ_SUSPECT, RING_TEMPT_ACT, RING_TEMPT_STEP,
    SKIP_UNTAP_BIT,
};

/// The flag of the object's facts word that `id` sets or clears, if it names one.
const fn flag_of(id: u8) -> Option<u8> {
    match id {
        OBJ_MONSTROUS => Some(designation::MONSTROUS),
        OBJ_RENOWNED => Some(designation::RENOWNED),
        OBJ_SADDLED => Some(designation::SADDLED),
        DESIGNATE_LEAVES_EXILED => Some(gx_state::facts::id::UNEARTHED),
        _ => None,
    }
}

/// Whether `DESIGNATE obj, id` is a next-untap lock (CR 502.3, 109.5).
const fn is_untap_lock(id: u8) -> bool {
    matches!(id, OBJ_SKIP_UNTAP | OBJ_SKIP_YOUR_UNTAP)
}

/// Whether a player who can't become the monarch is kept from it (CR 101.2, 726.2), by an instruction and by
/// combat damage.
#[inline]
pub(crate) fn crown_can_be_barred() -> bool {
    // Engine point (CR 101.2): wrong, they become the monarch.
    !gx_state::mutant::on("barred-seat-is-monarch")
}

/// The `Act` cause a `DESIGNATE obj, id, seat` stages, for the ids that name one.
fn obj_act_cause(id: u8) -> Option<u8> {
    match id {
        OBJ_CONNIVED => Some(act_kind::CONNIVED),
        OBJ_CREWED => Some(act_kind::CREWED),
        gx_prog::enter::DESIGNATE_EXPLORED => Some(act_kind::EXPLORED),
        gx_prog::enter::DESIGNATE_EXPLOITED => Some(act_kind::EXPLOITED),
        _ => None,
    }
}

/// Whether `v` has the room designation `id` keeps for a value; an act's has an amount above its low byte.
fn fits(id: u16, v: u32) -> bool {
    id <= 0xff && (v <= 0xffff || id == u16::from(gx_prog::enter::DESIGNATE_ACT))
}

impl Exec<'_> {
    /// Runs one of PHASE_OUT, PHASE_IN, PHASE_ALL, DESIGNATE, UNDESIGNATE (CR 702.26, 726, 727).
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
        let _ = chance;
        let (op, pc) = (at.ins.op, at.pc);
        let [a, b, c] = at.ins.args;
        // A dead operand skips the op (CR 608.2b).
        let Some(x) = self.val(at.routine, a, pc, op)? else {
            return Ok(());
        };
        match op {
            Opcode::PhaseOut | Opcode::PhaseIn => {
                // CR 101.2, 614.17: what can't phase in stays out, and what waits for it too (702.26g).
                let come = Event::new(K::PhaseIn, 0).with_a(x);
                if let Some(si) = live(g, x)
                    && (op == Opcode::PhaseOut || !self.barred(g, d, &come))
                {
                    self.phase_with_attached(g, d, si, op == Opcode::PhaseOut, pc)?;
                }
                Ok(())
            }
            Opcode::PhaseAll => {
                if x >= SEAT_LIMIT || matches!(a, Arg::Ctx(Ctx::EventA)) {
                    let come = Event::new(K::PhaseIn, 0).with_a(x);
                    if x >= SEAT_LIMIT
                        && let Some(si) = live(g, x)
                        && !self.barred(g, d, &come)
                    {
                        self.phase_with_attached(g, d, si, false, pc)?;
                    }
                    return Ok(());
                }
                let s = Self::seat(g, x, pc, op)?;
                self.phase_all(g, d, s, pc)
            }
            _ => {
                let id = Self::imm(b);
                let Some(v) = self.val(at.routine, c, pc, op)? else {
                    return Ok(());
                };
                if op == Opcode::Designate && id == u16::from(gx_prog::enter::DESIGNATE_ABOUT_TO) {
                    if self.replaced(g, d, (x, 0, v), pc)? {
                        self.set(c, 0);
                    }
                    return Ok(());
                }
                if x >= SEAT_LIMIT
                    && op == Opcode::Designate
                    && let Some(done) = self.of_two(g, d, x, (id, v), pc)
                {
                    return done;
                }
                if !fits(id, v) {
                    return Err(ExecError::Operand { pc, op });
                }
                if x >= SEAT_LIMIT {
                    return self.designate_object(g, d, x, (op, id, v), pc);
                }
                let s = Self::seat(g, x, pc, op)?;
                // CR 800.4a, 726.4, 101.3: a seat that left the game cannot be
                // designated, undesignated, or tempted by the Ring.
                if each::left(g, s) {
                    return Ok(());
                }
                if op == Opcode::Designate && id as u8 == RING_TEMPT_STEP {
                    return self.ring_tempt_level::<J, L, G>(g, d, log, s, v as u16, pc);
                }
                // CR 701.52a: what the roll visits is found and staged with it.
                let act = u16::from(gx_prog::enter::DESIGNATE_ACT);
                if op == Opcode::Designate && id == act && v as u8 == act_kind::ROLLED_TO_VISIT {
                    return self.roll_to_visit(g, d, (s, v >> 8, pc));
                }
                if op == Opcode::Designate
                    && let Some(r) = self.seat_act(g, (id as u8, s, v), pc)
                {
                    return r;
                }
                // CR 101.2: one who can't become the monarch does not, and whoever was stays it.
                let crowns = crown_can_be_barred()
                    && op == Opcode::Designate
                    && id == u16::from(designation::MONARCH);
                if crowns && self.cant(g, d, (s, CANT_BECOME_MONARCH), pc)? {
                    return Ok(());
                }
                self.designate(g, s, id as u8, v, op == Opcode::Designate, pc)
            }
        }
    }

    /// `DESIGNATE` or `UNDESIGNATE`, `op`, of the object `x` with the designation or act `id` and its value `v`.
    fn designate_object<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        x: u32,
        (op, id, v): (Opcode, u16, u32),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        if id == u16::from(gx_prog::enter::DESIGNATE_ACT) && op == Opcode::Designate {
            return self.obj_did(g, (x, v), pc);
        }
        if op == Opcode::Undesignate && id as u8 == OBJ_SUSPECT {
            return self.unsuspect(g, x, pc);
        }
        if op == Opcode::Designate && id as u8 == OBJ_EXERT {
            return self.exert(g, x, v, pc);
        }
        if op == Opcode::Designate && is_untap_lock(id as u8) {
            return self.skip_next_untap(g, x, (id as u8, v), pc);
        }
        if id as u8 == OBJ_PREPARED {
            return self.prepare(g, d, x, op == Opcode::Designate, pc);
        }
        if let Some(c) = obj_act_cause(id as u8).filter(|_| op == Opcode::Designate) {
            return self.stage_obj_act(g, x, v, c, pc);
        }
        if let Some(des) = flag_of(id as u8) {
            return self.flag_designation(g, x, (des, v), op == Opcode::Designate, pc);
        }
        Err(ExecError::Unsupported(op))
    }

    /// Whether an effect has something else done in place of the keyword action `what` that the permanent `obj`, or for
    /// 0 the player `seat`, is about to do (CR 614.1a, 614.6): it is staged then, and the op is over once that is done.
    pub(in crate::exec) fn replaced<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (obj, seat, what): (u32, u8, u32),
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        let ev = Event::new(K::Act, 0)
            .with_cause(act_kind::ABOUT_TO)
            .with_a(obj)
            .with_c(what)
            .with_seat(seat);
        let taken = crate::replace::takes_place(g, d, &mut self.work.derive, &ev)
            .map_err(|e| ExecError::Act { pc, err: e.into() })?;
        if taken {
            self.stage(ev, pc)?;
        }
        Ok(taken)
    }

    /// `DESIGNATE obj, DESIGNATE_ACT, kind`: stages the `Act` of `kind`, `a` the object and `seat` the ability's
    /// controller (CR 603.2, 702.100b).
    fn obj_did<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        (obj, kind): (u32, u32),
        pc: u16,
    ) -> Result<(), ExecError> {
        let kind = u8::try_from(kind).ok().filter(|&k| act_kind::recorded(k));
        let op = Opcode::Designate;
        let Some(kind) = kind else {
            return Err(ExecError::Operand { pc, op });
        };
        if kind == act_kind::OPENED {
            return self.opened(g, obj, pc);
        }
        let ev = Event::new(K::Act, 0)
            .with_a(obj)
            .with_seat(self.ctx_of(Ctx::Controller) as u8)
            .with_cause(kind);
        self.stage(ev, pc)
    }

    /// `DESIGNATE obj, OBJ_CONNIVED | OBJ_CREWED | DESIGNATE_EXPLORED, seat` (CR
    /// 701.50f, 702.122e, 701.44b): stages the
    /// `Act` of `cause`, `a` the object and `seat` its controller.
    fn stage_obj_act<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        seat: u32,
        cause: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        if cause == act_kind::EXPLOITED {
            return self.stage_exploited(g, obj, seat, pc);
        }
        // CR 701.44a: an explore says beside the seat which card it revealed.
        let (seat, card) = match cause {
            act_kind::EXPLORED => (seat & 0xFF, seat >> 8),
            _ => (seat, 0),
        };
        let s = Self::seat(g, seat, pc, Opcode::Designate)?;
        if each::left(g, s)
            || (cause == act_kind::CREWED && gx_state::mutant::on("crewed-not-heard"))
        {
            return Ok(());
        }
        let ev = Event::new(K::Act, 0)
            .with_a(obj)
            .with_b(card)
            .with_seat(s)
            .with_cause(cause);
        self.stage(ev, pc)
    }

    /// `DESIGNATE obj, DESIGNATE_EXPLOITED, seat` (CR 702.110b): stages the `Act`
    /// that the resolving ability's source exploited `obj`, which `seat`
    /// sacrifices in the same batch.
    fn stage_exploited<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        seat: u32,
        pc: u16,
    ) -> Result<(), ExecError> {
        let s = Self::seat(g, seat, pc, Opcode::Designate)?;
        let source = self.ctx_of(Ctx::Source);
        // A creature that left before its ability resolved exploits nothing.
        if live(g, source).is_none() {
            return Ok(());
        }
        let ev = Event::new(K::Act, 0)
            .with_a(source)
            .with_b(obj)
            .with_seat(s)
            .with_cause(act_kind::EXPLOITED);
        self.stage(ev, pc)
    }

    /// The `DESIGNATE` ids of a seat that name an act, not a designation:
    /// `RING_TEMPT_ACT` (CR 701.54d), `DESIGNATE_DAY_NIGHT` (CR 732.1) and
    /// `DESIGNATE_AMASSED` (CR 701.47b), `DESIGNATE_PROLIFERATED` (CR 701.34a),
    /// `DESIGNATE_ACT` (CR 603.2);
    /// `None` for any other id.
    fn seat_act<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        (id, seat, v): (u8, u8, u32),
        pc: u16,
    ) -> Option<Result<(), ExecError>> {
        match id {
            RING_TEMPT_ACT => {
                // Engine point (CR 701.54d): wrong, a seat with no Ring-bearer
                // is not tempted, so no trigger hears it.
                if gx_state::mutant::on("ring-tempt-needs-creature")
                    && !self.has_ring_bearer(g, seat)
                {
                    return Some(Ok(()));
                }
                let ev = Event::new(K::Act, 0)
                    .with_seat(seat)
                    .with_cause(act_kind::RING_TEMPTS);
                Some(self.stage(ev, pc))
            }
            gx_prog::enter::DESIGNATE_UNTAP_SKIP => Some(self.skip_types(g, seat, v as u16, pc)),
            gx_prog::enter::DESIGNATE_DAY_NIGHT => Some(self.set_day_night(g, v as u8, pc)),
            // CR 701.47b: the seat amassed, whatever the amass could do.
            gx_prog::enter::DESIGNATE_AMASSED => {
                let ev = Event::new(K::Act, 0)
                    .with_seat(seat)
                    .with_cause(act_kind::AMASSED);
                Some(self.stage(ev, pc))
            }
            // CR 701.34a: the seat proliferated, whatever it chose.
            gx_prog::enter::DESIGNATE_PROLIFERATED => {
                let ev = Event::new(K::Act, 0)
                    .with_seat(seat)
                    .with_cause(act_kind::PROLIFERATED);
                Some(self.stage(ev, pc))
            }
            gx_prog::enter::DESIGNATE_ACT => {
                let (kind, amount) = (v as u8, (v as i32 >> 8).max(0) as u32);
                if !act_kind::recorded(kind) {
                    let op = Opcode::Designate;
                    return Some(Err(ExecError::Operand { pc, op }));
                }
                let heard = crate::act::acts_on::heard(self.work.derive.prog);
                if kind == act_kind::CLAIMED && !heard {
                    return Some(Ok(()));
                }
                let ev = Event::new(K::Act, 0)
                    .with_b(amount)
                    .with_seat(seat)
                    .with_cause(kind);
                Some(self.stage(ev, pc))
            }
            _ => None,
        }
    }

    /// `DESIGNATE seat, DESIGNATE_DAY_NIGHT, v` (CR 732.1): one `SetFace` of
    /// the day and night change when the game is not already so; the effect
    /// of one that already is does nothing (so no trigger hears it).
    fn set_day_night<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        to: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        use gx_state::event::emit::face_change::{self, day_night};
        if !(day_night::DAY..=day_night::NIGHT).contains(&to) || g.regions().header.day_night == to
        {
            return Ok(());
        }
        let ev = Event::new(K::SetFace, 0)
            .with_c(u32::from(to))
            .with_cause(face_change::DAY_NIGHT);
        self.stage(ev, pc)
    }

    /// Whether the batch already holds this very event.
    fn adds_nothing(&self, ev: &Event) -> bool {
        self.work.staged.iter().take(self.staged).any(|e| e == ev)
    }

    /// Whether the batch already holds an event of `kind` for `obj`.
    pub(in crate::exec) fn staged_for(&self, kind: K, obj: u32) -> bool {
        self.work
            .staged
            .get(..self.staged)
            .is_some_and(|rows| rows.iter().any(|e| e.kind == kind as u8 && e.a == obj))
    }

    /// Stages `PhaseOut` (`out == true`) or `PhaseIn` (`out == false`) for the
    /// battlefield permanent in slot `si` when it is not already in that state,
    /// returning whether `si` needed to change state. When staging `PhaseIn`,
    /// also stages in the same batch the end of any live `PHASE_UNTIL` delayed record
    /// naming the permanent, or of its place in the set one holds (CR 610.4a).
    fn phase_one<G: EmitStore + Source, D: Buffer>(
        &mut self,
        g: &mut G,
        d: &mut D,
        si: usize,
        out: bool,
        pc: u16,
    ) -> Result<bool, ExecError> {
        let obj = {
            let r = g.regions();
            let n = r.n;
            let Some(s) = r.slots.get(si) else {
                return Ok(false);
            };
            let is_out = s.status & status::PHASED_OUT != 0;
            if s.zone != zone::battlefield(n) || is_out == out {
                return Ok(false);
            }
            ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            }
            .to_u32()
        };
        let kind = if out { K::PhaseOut } else { K::PhaseIn };
        if !self.staged_for(kind, obj) {
            self.stage(Event::new(kind, 0).with_a(obj), pc)?;
            if let Some(ev) = crate::control::phasing::unattach_point(g, si, out) {
                self.stage(ev, pc)?;
            }
            if !out {
                let mut from = 0;
                while let Some((end, next)) = crate::control::phasing::phase_until_row(g, obj, from)
                {
                    self.stage(end, pc)?;
                    from = next;
                }
                // An object that phases in is phased out directly again: its
                // `phased_indirect` bit goes with the phase-in (702.26g).
                self.mark_indirect(g, si, false, pc)?;
                if let Some(ev) = crate::control::phasing::leaver_wait_over(g, si) {
                    self.stage(ev, pc)?;
                }
                // CR 723.3c: a prepared permanent has its copy again as it phases in.
                self.prepare_again(g, d, si, pc)?;
            }
        }
        Ok(true)
    }

    /// Stages `Designate` (`on`) or `Undesignate` of the `phased_indirect` fact
    /// on slot `si` in this batch, unless the word already holds the value
    /// (D-ARCH1: `Designate` is the only writer of the facts word; 702.26a,
    /// 702.26g).
    fn mark_indirect<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        si: usize,
        on: bool,
        pc: u16,
    ) -> Result<(), ExecError> {
        if crate::control::phasing::phased_indirect(g, si) == on {
            return Ok(());
        }
        let obj = {
            let r = g.regions();
            let Some(s) = r.slots.get(si) else {
                return Ok(());
            };
            ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            }
            .to_u32()
        };
        let kind = if on { K::Designate } else { K::Undesignate };
        let ev = Event::new(kind, 0)
            .with_a(obj)
            .with_c(u32::from(facts::id::PHASED_INDIRECT));
        // Its host may phase out by itself and with what that is attached to: one row is enough.
        if self.adds_nothing(&ev) {
            return Ok(());
        }
        self.stage(ev, pc)
    }

    /// CR 702.26b, 702.26g, 610.4, 610.4a: `si` phases out or in, with what is
    /// attached. An attachment that phases out with it gets the
    /// `phased_indirect` fact (`gx_state::facts`, D-ARCH1) and then cannot
    /// phase in alone (702.26g); an attachment that phased out on its own is
    /// not marked, so it phases in on its own (702.26a). An already phased-in
    /// host does not touch its attachments (702.26b, 702.26g), and when
    /// phasing in, an attachment waiting on its own "until" event stays phased
    /// out (610.4a).
    fn phase_with_attached<G: EmitStore + Source, D: Buffer>(
        &mut self,
        g: &mut G,
        d: &mut D,
        si: usize,
        out: bool,
        pc: u16,
    ) -> Result<(), ExecError> {
        if !out && crate::control::phasing::phased_indirect(g, si) {
            return Ok(());
        }
        if !self.phase_one(g, d, si, out, pc)?
            || (out && crate::control::phasing::attachments_stay_point())
        {
            return Ok(());
        }
        // At any depth (702.26g): what is attached to an attachment goes with that.
        let mut walk = crate::control::phasing::Attached::to(si, out);
        while let Some(x) = walk.next(g.regions().slots) {
            // 702.26g: only an attachment that phased out with this host
            // comes in with it; out, every attachment that was phased in
            // phases out with it and is then marked indirect.
            if !out
                && (crate::control::phasing::phased_until(g, x as u16)
                    || !crate::control::phasing::phased_indirect(g, x))
            {
                continue;
            }
            // Phasing in, `phase_one` already clears the mark (702.26g).
            if self.phase_one(g, d, x, out, pc)? {
                walk.enter();
                if out {
                    self.mark_indirect(g, x, true, pc)?;
                }
            }
        }
        Ok(())
    }

    /// `PHASE_ALL seat`: everything the seat controls phases out.
    fn phase_all<G: EmitStore + Source, D: Buffer>(
        &mut self,
        g: &mut G,
        d: &mut D,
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
                self.phase_with_attached(g, d, si, true, pc)?;
            }
        }
        Ok(())
    }

    /// A seat's speed is a designation whose value is the speed (CR 702.179f).
    fn designate_speed<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        seat: u8,
        id: u8,
        value: u32,
        on: bool,
        pc: u16,
    ) -> Result<(), ExecError> {
        // Wrong engine (scenario mutant, CR 702.179f): the speed is never written.
        if gx_state::mutant::on("speed-designate-ignored") {
            return Ok(());
        }
        if g.regions()
            .seats
            .get(usize::from(seat))
            .is_none_or(|x| on && u32::from(x.speed) == value)
        {
            return Ok(());
        }
        let kind = if on { K::Designate } else { K::Undesignate };
        let word = u32::from(id) | value << 8;
        let ev = Event::new(kind, 0).with_seat(seat).with_c(word);
        self.stage(ev, pc)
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
        if id == designation::SPEED {
            return self.designate_speed(g, seat, id, value, on, pc);
        }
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
        // Engine point (CR 702.131a): ascend gives the blessing to every seat,
        // not only the one that controls ten permanents.
        if on && id == designation::CITYS_BLESSING && gx_state::mutant::on("blessing-to-every-seat")
        {
            for s in (0..n).filter(|&s| s != usize::from(seat) && !has(g, s)) {
                let ev = Event::new(K::Designate, 0).with_seat(s as u8).with_c(word);
                self.stage(ev, pc)?;
            }
        }
        // One holder at a time: the others lose it as this seat takes it.
        // Engine point (CR 702.131c): wrong, the city's blessing has one holder too.
        let one_holder = matches!(id, designation::MONARCH | designation::INITIATIVE)
            || (id == designation::CITYS_BLESSING && crate::control::ascend::one_holder_point());
        if on && one_holder {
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

    /// `UNDESIGNATE obj, OBJ_SUSPECT, #0` (CR 701.60a): ends every live
    /// suspect record on `obj`. Does nothing if `obj` is gone or not suspected.
    fn unsuspect<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        pc: u16,
    ) -> Result<(), ExecError> {
        // Engine point (CR 701.60a): wrong, an unsuspect does nothing.
        if gx_state::mutant::on("unsuspect-ignored") {
            return Ok(());
        }
        let Some(si) = live_existing(g, obj) else {
            return Ok(());
        };
        let target = {
            let r = g.regions();
            let Some(s) = r.slots.get(si) else {
                return Ok(());
            };
            ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            }
            .to_u32()
        };
        let prog = self.work.derive.prog;
        let mut ends = [0u16; 8];
        let mut n = 0;
        {
            let r = g.regions();
            for (k, rec) in r.ce.iter().enumerate() {
                let free = r
                    .ce_free
                    .get(k / 32)
                    .is_some_and(|w| w & (1 << (k % 32)) != 0);
                if free || rec.scope != target {
                    continue;
                }
                let suspect = prog
                    .part(rec.routine, rec.part)
                    .is_some_and(|p| crate::control::combat::require::is_suspect(&p));
                if suspect && let Some(slot) = ends.get_mut(n) {
                    *slot = k as u16;
                    n += 1;
                }
            }
        }
        for &k in ends.iter().take(n) {
            let dup = self.work.staged.get(..self.staged).is_some_and(|rows| {
                rows.iter()
                    .any(|e| e.kind == K::CeEnd as u8 && e.c() == u32::from(k))
            });
            if !dup {
                self.stage(Event::new(K::CeEnd, 0).with_c(u32::from(k)), pc)?;
            }
        }
        if n != 0 {
            self.flag_designation(g, target, (gx_state::facts::id::SUSPECTED, 0), false, pc)?;
        }
        Ok(())
    }

    /// `DESIGNATE seat, RING_TEMPT_STEP, emblem_card` (CR 701.54a, 701.54c):
    /// creates The Ring emblem in the command zone on the seat's first tempt,
    /// then designates the seat's `ring_level` fact one higher (D-ARCH1).
    fn ring_tempt_level<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        seat: u8,
        emblem_card: u16,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        self.need_flush(pc)?;
        let level = crate::control::combat::require::ring_level(g, seat);
        if level == 0 {
            let (slot, cmd) = {
                let r = g.regions();
                let slot = free_scan::first_set_from(r.free, 0, r.slots.len())
                    .ok_or(ExecError::Slots(pc))?;
                (slot, zone::command(r.n))
            };
            let ev = Event::zone_move(
                0,
                slot as u32 | u32::from(emblem_card) << 16,
                pack_dest(cmd, Pos::Top),
                Cause::Create,
            )
            .with_b(u32::from(emblem_card) | u32::from(seat) << 24);
            self.stage(ev, pc)?;
            self.flush::<J, L, G>(g, d, log, pc)?;
        }
        // Engine point (CR 701.54c): wrong, the Ring tempts no seat past its
        // first level.
        let next = if gx_state::mutant::on("ring-stuck-at-one") {
            1
        } else {
            level.saturating_add(1).min(u16::from(u8::MAX))
        };
        let ev = Event::new(K::Designate, 0)
            .with_seat(seat)
            .with_c(u32::from(gx_state::facts::id::RING_LEVEL) | u32::from(next) << 8);
        self.stage(ev, pc)
    }

    /// `DESIGNATE obj, OBJ_MONSTROUS|OBJ_RENOWNED, value` / `UNDESIGNATE obj, ..`
    /// (CR 701.37a, 701.37b, 702.112a, 702.112b): sets or clears the monstrous
    /// or renowned flag of a live battlefield permanent in its facts word
    /// (`gx_state::facts`, D-ARCH1). The value is no part of the flag: the event keeps the X of the
    /// ability that made a permanent monstrous for its triggers (CR 701.37c). Engine point `renowned-not-designated`: the renowned write is
    /// dropped. A
    /// permanent that is gone, phased out (CR 702.26b) or not on the
    /// battlefield is a no-op, as the store refuses a designation outside its
    /// zone.
    pub(in crate::exec) fn flag_designation<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        (des, value): (u8, u32),
        on: bool,
        pc: u16,
    ) -> Result<(), ExecError> {
        if des == designation::RENOWNED && gx_state::mutant::on("renowned-not-designated") {
            return Ok(());
        }
        // Engine point (CR 614.1a, wrong): the "instead" is no source, so the permanent is not marked.
        if des == gx_state::facts::id::UNEARTHED && gx_view::repl_index::rebound::instead_ignored()
        {
            return Ok(());
        }
        let Some(si) = live_existing(g, obj) else {
            return Ok(());
        };
        // CR 702.171b: a saddled permanent stays so, and does not become saddled for the first time again.
        // Engine point (CR 603.2): wrong, it does.
        if on
            && des == designation::SADDLED
            && g.regions()
                .facts
                .get(si)
                .is_some_and(|&w| gx_state::facts::get(w, gx_state::facts::SADDLED) != 0)
            && !gx_state::mutant::on("saddled-again-is-heard")
        {
            return Ok(());
        }
        let target = {
            let r = g.regions();
            let Some(sl) = r.slots.get(si) else {
                return Ok(());
            };
            if sl.zone != zone::battlefield(r.n) {
                return Ok(());
            }
            ObjRef {
                slot: si as u16,
                incarnation: sl.incarnation,
            }
            .to_u32()
        };
        let k = if on { K::Designate } else { K::Undesignate };
        let c = u32::from(des) | (value & 0xffff) << 8;
        self.stage(Event::new(k, 0).with_a(target).with_c(c), pc)
    }

    /// `DESIGNATE obj, code, n` of a row of [`gx_prog::enter::ENTERS_WITH`] (CR 614.1c, 614.12):
    /// the spell `obj` enters with `n` more of that row's counters, added to what earlier effects
    /// gave it. An object that is no spell on the stack any more gets nothing (CR 608.2b); a sum
    /// past 65,535 ends the routine by name.
    fn enters_with<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        (link, n): (u16, u32),
        pc: u16,
    ) -> Result<(), ExecError> {
        // CR 107.1b: less than none is none.
        let n = amount(n);
        let Some(si) = live(g, obj).filter(|_| n != 0) else {
            return Ok(());
        };
        let r = g.regions();
        if r.slots.get(si).is_none_or(|s| s.zone != zone::stack(r.n)) {
            return Ok(());
        }
        // Engine point (CR 614.1c): wrong, a second effect replaces what the first gave.
        let had = if gx_state::mutant::on("spell-given-counters-replaced") {
            0
        } else {
            crate::act::entering::spell_fact::given(&r, obj)
                .find(|(k, _)| k.link == link)
                .map_or(0, |(_, n)| u32::from(n))
        };
        // A number that carries its condition adds up under that one alone (CR 702.54c).
        let sum = match link == gx_prog::enter::under::LINK {
            true => gx_prog::enter::under::add(had as u16, n as u16),
            false => u16::try_from(had.saturating_add(n)).ok(),
        };
        let Some(sum) = sum else {
            return Err(ExecError::Operand {
                pc,
                op: Opcode::Designate,
            });
        };
        let b = u32::from(link) | u32::from(sum) << 16;
        self.stage(Event::new(K::LinkSet, 0).with_a(obj).with_b(b), pc)
    }

    /// The `DESIGNATE` ids whose value is no designation's: the other creature of a pair (CR 702.95b),
    /// the player an Aura goes to (CR 701.3a), the choice a permanent keeps (CR 607.2d), and those of [`Self::of_entering`]; `None` for another id.
    fn of_two<G: EmitStore + Source, D: Buffer>(
        &mut self,
        g: &mut G,
        d: &mut D,
        obj: u32,
        (id, v): (u16, u32),
        pc: u16,
    ) -> Option<Result<(), ExecError>> {
        if id == u16::from(gx_prog::enter::DESIGNATE_PAIR) {
            return Some(self.pair(g, d, (obj, v), pc));
        }
        if id == u16::from(gx_prog::enter::DESIGNATE_ATTACH_TO_PLAYER) {
            return Some(self.attach_to_player(g, d, (obj, v), pc));
        }
        if id as u8 == gx_prog::enter::DESIGNATE_KEEP_CHOICE {
            return Some(self.keep_choice(g, obj, ((id >> 8) as u8, v), pc));
        }
        self.of_entering(g, obj, (id, v), pc)
    }

    /// The `DESIGNATE` ids that say how an object enters: the counters its spell gives it, or the gate of
    /// what follows ([`Self::enters_when`]); `None` for another id.
    fn of_entering<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        (id, v): (u16, u32),
        pc: u16,
    ) -> Option<Result<(), ExecError>> {
        if let Some(link) = gx_prog::enter::given_link(id) {
            return Some(self.enters_with(g, obj, (link, v), pc));
        }
        (id as u8 == gx_prog::enter::DESIGNATE_ENTERS_WHEN)
            .then(|| self.enters_when(g, obj, (id, v), pc))
    }

    /// `DESIGNATE obj, DESIGNATE_ENTERS_WHEN, f` (CR 614.1c, 614.12): stages the gate of the counters
    /// staged next for `obj`, which a staged move makes; nothing when none does.
    fn enters_when<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        (id, f): (u16, u32),
        pc: u16,
    ) -> Result<(), ExecError> {
        let f = u16::try_from(f).map_err(|_| ExecError::Operand {
            pc,
            op: Opcode::Designate,
        })?;
        let staged = self.work.staged.get(..self.staged).unwrap_or(&[]);
        if !crate::act::entering::made(g, staged, staged.len(), obj) {
            return Ok(());
        }
        let tapped = id & gx_prog::enter::ENTERS_WHEN_TAPPED != 0;
        let gate = crate::act::entering::when::row(obj, (self.routine_id(g), f), tapped);
        self.stage(gate, pc)
    }

    /// `DESIGNATE obj, OBJ_EXERT, seat` (CR 701.43, 701.43a): marks a live,
    /// phased-in battlefield permanent exerted so it does not untap during
    /// `seat`'s next untap step, stored as a seat bitmask in [`EXERT_LINK`].
    fn exert<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        seat: u32,
        pc: u16,
    ) -> Result<(), ExecError> {
        let s = Self::seat(g, seat, pc, Opcode::Designate)?;
        let Some(si) = live_existing(g, obj) else {
            return Ok(());
        };
        let (target, ok, prev) = {
            let r = g.regions();
            let Some(sl) = r.slots.get(si) else {
                return Ok(());
            };
            let target = ObjRef {
                slot: si as u16,
                incarnation: sl.incarnation,
            }
            .to_u32();
            let ok = (sl.zone == zone::battlefield(r.n)
                || gx_state::mutant::on("exert-off-battlefield"))
                && sl.status & status::PHASED_OUT == 0
                && (sl.status & status::TAPPED != 0
                    || !gx_state::mutant::on("exert-untapped-ignored"));
            let prev = crate::marks::used_rows(r.links_free, r.links.len())
                .filter_map(|i| r.links.get(i))
                .find(|rec| rec.owner == target && rec.link == EXERT_LINK)
                .map_or(0, |rec| rec.value);
            (target, ok, prev)
        };
        let bit = 1u16 << s;
        if !ok {
            return Ok(());
        }
        if prev & bit == 0 || gx_state::mutant::on("exert-twice-cancels") {
            let mask = if prev & bit != 0 {
                prev & !bit
            } else {
                prev | bit
            };
            self.stage(
                Event::new(K::LinkSet, 0)
                    .with_a(target)
                    .with_b(u32::from(EXERT_LINK) | (u32::from(mask) << 16)),
                pc,
            )?;
        }
        self.stage(
            Event::new(K::Act, 0)
                .with_a(target)
                .with_seat(s)
                .with_cause(act_kind::EXERTED),
            pc,
        )
    }

    /// `DESIGNATE seat, DESIGNATE_UNTAP_SKIP, v` (CR 502.3, 611.2a): a row
    /// [`UNTAP_SKIP`](crate::marks::link::UNTAP_SKIP) that the resolving object owns.
    fn skip_types<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        seat: u8,
        v: u16,
        pc: u16,
    ) -> Result<(), ExecError> {
        use crate::marks::link::{UNTAP_SKIP, UNTAP_SKIP_ALL};
        let Some(owner) = self.rule_owner(g) else {
            return Ok(());
        };
        let value = v & UNTAP_SKIP_ALL | (v & !UNTAP_SKIP_ALL) << 3 | u16::from(seat & 7);
        let ev = Event::new(K::LinkSet, 0)
            .with_a(owner)
            .with_b(u32::from(UNTAP_SKIP) | u32::from(value) << 16)
            .with_cause(gx_state::event::emit::LINK_BY_VALUE);
        self.stage(ev, pc)
    }

    /// `DESIGNATE obj, OBJ_SKIP_UNTAP, #0` (CR 502.3, 611.2a): marks a live,
    /// phased-in battlefield permanent so it does not untap during its current
    /// controller's next untap step, stored as [`SKIP_UNTAP_BIT`] in
    /// [`EXERT_LINK`]. With `id` `OBJ_SKIP_YOUR_UNTAP` (CR 109.5) the untap
    /// step is seat `value`'s, whoever controls the permanent: the seat's own bit,
    /// with no exert event. A permanent that is gone or phased out is not
    /// marked (CR 400.7, 702.26b).
    fn skip_next_untap<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        (id, value): (u8, u32),
        pc: u16,
    ) -> Result<(), ExecError> {
        let seat = if id == OBJ_SKIP_YOUR_UNTAP {
            Some(Self::seat(g, value, pc, Opcode::Designate)?)
        } else {
            None
        };
        let Some(si) = live_existing(g, obj) else {
            return Ok(());
        };
        let (target, ok, prev, base_ctl) = {
            let r = g.regions();
            let Some(sl) = r.slots.get(si) else {
                return Ok(());
            };
            let target = ObjRef {
                slot: si as u16,
                incarnation: sl.incarnation,
            }
            .to_u32();
            let ok = sl.zone == zone::battlefield(r.n) && sl.status & status::PHASED_OUT == 0;
            let prev = crate::marks::used_rows(r.links_free, r.links.len())
                .filter_map(|i| r.links.get(i))
                .find(|rec| rec.owner == target && rec.link == EXERT_LINK)
                .map_or(0, |rec| rec.value);
            (target, ok, prev, sl.controller())
        };
        // Engine point (CR 502.3, 611.2a): pin the permanent's controller at
        // resolution time instead of following controller changes.
        let bit = if let Some(s) = seat {
            // Engine point (CR 109.5): wrong, "your" is the player who controls
            // the permanent as the ability resolves.
            1u16 << if gx_state::mutant::on("your-untap-reads-controller") {
                usize::from(base_ctl)
            } else {
                usize::from(s)
            }
        } else if gx_state::mutant::on("skip-untap-pins-controller") {
            1u16 << base_ctl
        } else {
            SKIP_UNTAP_BIT
        };
        if !ok || prev & bit != 0 {
            return Ok(());
        }
        let mask = prev | bit;
        self.stage(
            Event::new(K::LinkSet, 0)
                .with_a(target)
                .with_b(u32::from(EXERT_LINK) | (u32::from(mask) << 16)),
            pc,
        )
    }
}
