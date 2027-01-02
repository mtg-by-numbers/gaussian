//! `gx-core::exec` `PERMIT` and `MAY_PLAY` (CR 601.3): `PERMIT` marks one card a player may play as
//! a permission of the program says; `MAY_PLAY` gives a card in exile suspend, or plots it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md)
//! ("Op catalogue") and [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md).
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
//! Cost: nothing unless one of them executes; one staged event, no
//! allocation and no scan.

use gx_prog::casting::exiled_gains;
use gx_prog::op::{Ctx, Opcode};
use gx_prog::side::{Permit, until};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_view::derive::Source;

use super::super::{Exec, ExecError, live};
use super::At;
use crate::control::cast::origin::{foretell, permit};
use crate::marks::link::{GIVEN_SUSPEND, PLAY_PERMIT, PLOTTED};
use gx_view::ce::linked::{Asker, COPIED, cards};

impl Exec<'_> {
    /// Permission `i` of this routine and its row in the program.
    pub(in crate::exec) fn permit_row<G: EmitStore + Source>(
        &self,
        g: &mut G,
        i: u16,
    ) -> Option<(&Permit, u16)> {
        let prog = self.work.derive.prog;
        let at = prog.permit_made(self.routine_id(g), u8::try_from(i).ok()?)?;
        Some((prog.permit(at)?, at))
    }

    /// The permission mark (`marks::link::PLAY_PERMIT`) by which `seat` may play the card `obj` as
    /// permission `i` of this routine says, given now (CR 601.3, 611.2a): `PERMIT`'s, and that of
    /// each op which exiles a card for a player to play. Two permissions on one card are two marks,
    /// unless they say the same.
    pub(super) fn permission<G: EmitStore + Source>(
        &self,
        g: &mut G,
        (obj, seat): (u32, u8),
        i: u16,
        (pc, op): (u16, Opcode),
    ) -> Result<Event, ExecError> {
        let Some((p, row)) = self.permit_row(g, i) else {
            return Err(ExecError::Operand { pc, op });
        };
        let r = g.regions();
        let now = (r.turn_plan.active, r.turn_plan.cursor);
        let mut value = permit::mark(p, row, seat, now);
        if p.one {
            // CR 611.2a: each permission for one card is another: the first of its rows not in use. Past
            // the last of them the game stops with a word: two would be one. One over cards named one by
            // one has its row on each of them, so no card may have it yet.
            let taken = |v: u16| {
                crate::marks::used_rows(r.links_free, r.links.len())
                    .filter_map(|i| r.links.get(i))
                    .any(|l| {
                        (l.owner == obj || !p.exiled_with)
                            && l.link == PLAY_PERMIT
                            && permit::alike(l.value, v)
                    })
            };
            let given = |k| permit::mark(p, row + k, seat, now);
            // Engine point: wrong, the second permission of an ability is the first again.
            if !gx_state::mutant::on("one-of-permits-are-one") {
                value = (0..gx_prog::side::ONE_ROWS)
                    .map(given)
                    .find(|&v| !taken(v))
                    .ok_or(ExecError::Emit {
                        pc,
                        row: 0,
                        err: gx_state::event::EmitError::Capacity(
                            gx_state::journal::CapacityExceeded {
                                what: gx_state::journal::Capacity::Pool,
                                need: 1,
                                free: 0,
                            },
                        ),
                    })?;
            }
        }
        Ok(Event::new(K::LinkSet, 0)
            .with_a(obj)
            .with_b(u32::from(PLAY_PERMIT) | (u32::from(value) << 16))
            .with_cause(gx_state::event::emit::LINK_BY_VALUE))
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
        // CR 607.2a, 608.2h: the cards exiled with a source that is gone are still those.
        let named = |p: (&Permit, u16)| p.0.exiled_with;
        if live(g, obj).is_none() && !self.permit_row(g, Self::imm(i)).is_some_and(named) {
            return Ok(());
        }
        if self.permit_row(g, Self::imm(i)).is_some_and(named) && self.names_nothing(g, obj, at)? {
            return Ok(());
        }
        let seat = Self::seat(g, who, pc, op)?;
        let held = |p: (&Permit, u16)| p.0.until == until::ITS_EXILER_IS_CONTROLLED;
        if self.permit_row(g, Self::imm(i)).is_some_and(held) && !self.holds_source(g, seat) {
            return Ok(());
        }
        let ev = self.permission(g, (obj, seat), Self::imm(i), (pc, op))?;
        let another = |p: (&Permit, u16)| p.0.until == until::ANOTHER_IS_EXILED;
        if self.permit_row(g, Self::imm(i)).is_some_and(another) {
            self.end_earlier(g, (obj, (ev.b >> 16) as u16), pc)?;
        }
        // CR 406.3: a player instructed to play a card exiled face down may look at it.
        // Wrong engine (`permit-face-down-not-shown-to-player`): leaves it hidden from them.
        if !gx_state::mutant::on("permit-face-down-not-shown-to-player")
            && let Some(si) = live(g, obj)
            && let r = g.regions_ref()
            && r.slots.get(si).is_some_and(|s| {
                s.zone == gx_state::zone::exile(r.n)
                    && s.status & gx_state::zone::status::FACE_DOWN != 0
            })
        {
            self.stage(Event::new(K::LookAt, 0).with_a(obj).with_b(1 << seat), pc)?;
        }
        self.stage(ev, pc)
    }

    /// Whether "for as long as you control this" begins for `seat` (CR 611.2b): the source is theirs, and has
    /// been since the ability triggered.
    #[cold]
    fn holds_source<G: EmitStore>(&self, g: &mut G, seat: u8) -> bool {
        let source = self.ctx_of(Ctx::Source);
        // Engine point (CR 611.2b): wrong, nobody asks as the ability resolves.
        gx_state::mutant::on("permit-begins-without-its-exiler")
            || permit::controls(&g.regions_ref(), seat, source)
                && !crate::act::while_over::is_over(
                    g,
                    self.stack_obj,
                    gx_state::event::emit::dur::WHILE_CONTROLLED,
                )
    }

    /// Ends the permissions with the mark `value`, one player's, on the cards but `obj` that the source of
    /// the resolving ability exiled before (CR 607.2a, 611.2a): "until you exile another card with this".
    /// `obj` is in exile now, so a card that went elsewhere instead has ended none (CR 614.6).
    #[cold]
    fn end_earlier<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        (obj, value): (u32, u16),
        pc: u16,
    ) -> Result<(), ExecError> {
        let by = Asker {
            source: self.ctx_of(Ctx::Source),
            link: 0,
            origin: self.origin(g),
        };
        let mut from = 0;
        loop {
            let r = g.regions_ref();
            let cells = (r.slots, r.links, r.links_free, r.n);
            // Engine points (CR 607.2a, 400.7): wrong, that of any source's card ends; none does.
            let any = gx_state::mutant::on("another-exile-by-any-source");
            let next = crate::marks::used_rows(r.links_free, r.links.len())
                .skip_while(|&i| i < from)
                .find(|&i| {
                    r.links.get(i).is_some_and(|l| {
                        let slot = gx_state::store::resolve(r.slots, ObjRef::from_u32(l.owner));
                        let mine = |s| any || super::linked::exiled_by(cells, by, s);
                        (l.link, l.value) == (PLAY_PERMIT, value)
                            && l.owner != obj
                            && slot.is_some_and(mine)
                    })
                });
            let Some(i) = next.filter(|_| !gx_state::mutant::on("another-exile-ends-nothing"))
            else {
                return Ok(());
            };
            self.stage(Event::new(K::LinkClear, 0).with_c(i as u32), pc)?;
            from = i + 1;
        }
    }

    /// Whether the resolving ability has the permission to play the cards exiled with its `source` from a
    /// card whose exiling ability `source` was not given: it then refers to nothing (CR 607.5a). If that
    /// one was given too, it is refused: a permission holds for the source's own exiles.
    fn names_nothing<G: EmitStore + Source>(
        &self,
        g: &mut G,
        source: u32,
        at: &At<'_, '_>,
    ) -> Result<bool, ExecError> {
        let origin = self.origin(g);
        // Engine point (CR 607.5a): wrong, it takes the cards the source's own ability exiled.
        if origin == 0
            || origin & COPIED != 0
            || gx_state::mutant::on("gained-permit-for-own-exiles")
        {
            return Ok(false);
        }
        let by = Asker {
            source,
            link: 0,
            origin,
        };
        if cards(crate::facts::pair_cells(&g.regions()), by)
            .next()
            .is_some()
        {
            return Err(ExecError::Unsupported(at.ins.op));
        }
        Ok(true)
    }

    /// `MAY_PLAY obj, #flags`: the card in exile that `obj` names has something it keeps while it is
    /// there: suspend (CR 702.62a), that its owner plotted it this turn (CR 702.170d) or that it
    /// became foretold this turn (CR 702.143d).
    pub(super) fn may_play_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let [a, b, _] = at.ins.args;
        let Some(obj) = self.val(at.routine, a, pc, op)? else {
            return Ok(());
        };
        let flags = Self::imm(b);
        let link = match flags {
            exiled_gains::SUSPEND => GIVEN_SUSPEND,
            exiled_gains::PLOTTED => PLOTTED,
            exiled_gains::FORETOLD => crate::marks::link::FORETOLD,
            _ => return Err(ExecError::Operand { pc, op }),
        };
        let ctl = (self.ctx.slots.get(Ctx::Controller as usize)).map_or(0, |&c| c as u8);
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
        let value = if link == GIVEN_SUSPEND {
            1
        } else {
            foretell::value(owner, r.turn_plan.turn_no)
        };
        let ev = Event::new(K::LinkSet, 0)
            .with_a(obj)
            .with_b(u32::from(link) | (u32::from(value) << 16));
        self.stage(ev, pc)
    }
}
