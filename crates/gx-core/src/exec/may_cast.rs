//! `gx-core::exec` `MAY_CAST` (CR 601.3): marks one card its controller may
//! cast from its graveyard until the turn ends; `MAY_PLAY` (CR 305.1) marks a
//! card in a graveyard its controller may play, a land too.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md)
//! ("Op catalogue") and [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md).
//!
//! For the live card `obj` the operand names, one `LinkSet` with
//! `a = obj` and `b = CAST_THIS_TURN | (seat << 16)`, where `seat` is the
//! resolving ability's controller (`ctx.controller`): the cast listing
//! (`control::cast::origin::turn_permit`) offers that card to that seat at
//! its own mana cost and with its normal timing, and no other seat. The mark
//! is a per-turn one (`marks::link::PER_TURN`): the turn sweep frees it when
//! any turn begins (CR 514.2), so the permission ends with the turn.
//!
//! A card that has left its zone since the target was chosen is a new object
//! (CR 400.7) and a gone one resolves to nothing: no row is written, so the
//! permission never names a card the ability did not mark. The row itself
//! dies with its object, because a `LinkSet` owner is an `ObjRef` (slot and
//! incarnation): a card moved out of the graveyard and back carries a new
//! incarnation and the old row no longer resolves to it.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.
//!
//! Cost: nothing unless a `MAY_CAST` op executes; one staged event, no
//! allocation and no scan.

use gx_prog::casting::exiled_gains;
use gx_prog::op::Ctx;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::derive::Source;

use super::super::{Exec, ExecError, live};
use super::At;
use crate::control::cast::origin::{exile_permit, foretell, permit};
use crate::marks::link::{CAST_THIS_TURN, EXILE_PERMIT, GIVEN_SUSPEND, PLAY_PERMIT, PLOTTED};

impl Exec<'_> {
    /// `MAY_CAST obj` (CR 601.3).
    pub(super) fn may_cast_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let op = ins.op;
        let [a, _, _] = ins.args;
        let Some(obj) = self.val(at.routine, a, pc, op)? else {
            return Ok(());
        };
        // CR 400.7: a card that has left its zone is a new object, and a gone
        // one is nothing to mark.
        if live(g, obj).is_none() {
            return Ok(());
        }
        let seat = self
            .ctx
            .slots
            .get(Ctx::Controller as usize)
            .copied()
            .unwrap_or(0) as u8;
        let ev = Event::new(K::LinkSet, 0)
            .with_a(obj)
            .with_b(u32::from(CAST_THIS_TURN) | (u32::from(seat) << 16));
        self.stage(ev, pc)
    }

    /// `MAY_PLAY obj, #flags` (CR 305.1, 601.3, 611.2a): the card `obj` names
    /// (in a graveyard or exile) may be played (cast, or played as a land
    /// unless bit 0 is set) by the resolving ability's controller for the
    /// window in bits 1..=2 (`0` this turn, `1` end of your next turn, `2` your
    /// next end step). The mark is the impulse permission's own row
    /// (`EXILE_PERMIT`), whose listing reads a card of a graveyard or exile.
    pub(super) fn may_play_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let op = ins.op;
        let [a, b, _] = ins.args;
        let Some(obj) = self.val(at.routine, a, pc, op)? else {
            return Ok(());
        };
        // CR 400.7: a card that has left its zone is a new object.
        if live(g, obj).is_none() {
            return Ok(());
        }
        let seat = self
            .ctx
            .slots
            .get(Ctx::Controller as usize)
            .copied()
            .unwrap_or(0) as u8;
        let r = g.regions();
        let now = (r.turn_plan.turn_no, r.turn_plan.active, r.turn_plan.cursor);
        let flags = Self::imm(b);
        if flags & (exiled_gains::SUSPEND | exiled_gains::PLOTTED) != 0 {
            return self.exiled_gains_step(g, (obj, flags, seat), pc);
        }
        let until = ((flags >> 1) & 3) as u8;
        let value = exile_permit::window(until, seat, now, flags & 1 != 0);
        let ev = Event::new(K::LinkSet, 0)
            .with_a(obj)
            .with_b(u32::from(EXILE_PERMIT) | (u32::from(value) << 16));
        self.stage(ev, pc)
    }

    /// `PERMIT obj, seat, #i` (CR 601.3, 611.2a): `seat` may play the card `obj` names as permission
    /// `i` of this routine says. A card that is gone is nothing to mark (CR 400.7).
    pub(super) fn permit_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let [a, b, i] = at.ins.args;
        let (Some(obj), Some(who)) = (
            self.val(at.routine, a, pc, op)?,
            self.val(at.routine, b, pc, op)?,
        ) else {
            return Ok(());
        };
        if live(g, obj).is_none() {
            return Ok(());
        }
        let seat = Self::seat(g, who, pc, op)?;
        let (prog, routine) = (self.work.derive.prog, self.routine_id(g));
        let row = u8::try_from(Self::imm(i))
            .ok()
            .and_then(|i| prog.permit_made(routine, i))
            .and_then(|at| Some((prog.permit(at)?, at)));
        let Some((p, row)) = row else {
            return Err(ExecError::Operand { pc, op });
        };
        let r = g.regions();
        let now = (r.turn_plan.active, r.turn_plan.cursor);
        let value = permit::mark(p, row, seat, now);
        // Two permissions on one card are two rows, unless they say the same.
        let ev = Event::new(K::LinkSet, 0)
            .with_a(obj)
            .with_b(u32::from(PLAY_PERMIT) | (u32::from(value) << 16))
            .with_cause(gx_state::event::emit::LINK_BY_VALUE);
        self.stage(ev, pc)
    }

    /// The forms of `MAY_PLAY` that give a card in exile something it keeps while it is there:
    /// suspend (CR 702.62a), or that its owner plotted it this turn (CR 702.170d).
    fn exiled_gains_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        (obj, flags, ctl): (u32, u16, u8),
        pc: u16,
    ) -> Result<(), ExecError> {
        let slot = live(g, obj);
        let r = g.regions();
        let owner = slot
            .and_then(|si| r.slots.get(si))
            .filter(|s| s.zone == gx_state::zone::exile(r.n))
            .map(gx_state::store::d01_store_identity_zones::Slot::owner);
        let Some(owner) = owner else {
            return Ok(());
        };
        // Wrong on purpose under the mutant: the ability's controller may cast it.
        let owner = match gx_state::mutant::on("plotted-for-another") {
            true => ctl,
            false => owner,
        };
        let (link, value) = if flags & exiled_gains::SUSPEND != 0 {
            (GIVEN_SUSPEND, 1)
        } else {
            (PLOTTED, foretell::value(owner, r.turn_plan.turn_no))
        };
        let ev = Event::new(K::LinkSet, 0)
            .with_a(obj)
            .with_b(u32::from(link) | (u32::from(value) << 16));
        self.stage(ev, pc)
    }
}
