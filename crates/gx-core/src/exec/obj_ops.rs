//! `gx-core::exec::obj_ops`: object and seat action handlers (`TAP`, `UNTAP`,
//! `REMOVE_DAMAGE`, `SHUFFLE`) and object-resolution helpers.
//!
//! Design: [02 "Op catalogue"](../../../../docs/hld/02-ir-program-filters.md#op-catalogue);
//! CR 400.7, 400.7e, 701.24, 701.26, 702.26b, 800.4a.

use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K, Regions};
use gx_state::rng::{ChanceSource, MAX_SHUFFLE};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, status};

use super::{Exec, ExecError, Routine, SEAT_LIMIT, amount, each, live};

/// Slot index of live `ObjRef` `v` if it exists (CR 702.26b: phased-out
/// battlefield permanents are treated as though they do not exist; [`ceased`]).
#[inline]
pub(super) fn live_existing<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> Option<usize> {
    let si = live(g, v)?;
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    let s = r.slots.get(si)?;
    (!(s.zone == bf && s.status & status::PHASED_OUT != 0 || ceased(&r, s))).then_some(si)
}

/// Whether the object `v` is the one it was: a permanent that is phased out has not left the battlefield
/// (CR 610.3a, 702.26d; [`ceased`]).
pub(super) fn has_not_left<G: EmitStore + ?Sized>(g: &mut G, v: u32) -> bool {
    // Engine point (CR 702.26d): wrong, one that is phased out has left.
    if gx_state::mutant::on("phased-out-source-has-left") {
        return live_existing(g, v).is_some();
    }
    let there = live(g, v);
    let r = g.regions();
    there
        .and_then(|si| r.slots.get(si))
        .is_some_and(|s| !ceased(&r, s))
}

/// Whether `s` is the resolving object itself, of a player who has left: its text goes on, but there is no
/// such object to find or act on any more (CR 608.2m, 800.4a).
pub(super) fn ceased<B: ?Sized>(r: &Regions<'_, B>, s: &Slot) -> bool {
    zone::ceased(s, r.n, zone::left_seats(&r.header.seat_fields))
        && !gx_state::mutant::on("departed-spell-moves-itself")
}

impl Exec<'_> {
    /// Resolves `v` to a slot index for a zone-moving action (`MOVE`, `EXILE`,
    /// `PUT_ONTO_BATTLEFIELD`): first tries a live, existing object (CR 702.26b),
    /// then falls back to CR 400.7e public-zone tracking through this frame's
    /// `EventGroup` LKI rows when a triggered ability tracks its triggering
    /// object into the public zone it moved to.
    #[inline]
    pub(super) fn find_for_action<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        v: u32,
    ) -> Option<usize> {
        if let Some(si) = live_existing(g, v) {
            return Some(si);
        }
        if v >= SEAT_LIMIT
            && let Some(group_at) = self.group
        {
            return Self::track_group_public(g, group_at, v);
        }
        None
    }

    /// CR 400.7e public-zone lookup in `group_at`'s LKI rows: finds `l.new_ref`
    /// only while the triggering object remains in the public zone `l.to` it
    /// entered (and is not phased out, CR 702.26b).
    #[cold]
    #[inline(never)]
    fn track_group_public<G: EmitStore + ?Sized>(
        g: &mut G,
        group_at: u16,
        v: u32,
    ) -> Option<usize> {
        let l = crate::act::lki::group_lki_row(g, group_at, v)?;
        let n = g.regions().n;
        if !zone::kind(l.to, n).is_public() || l.new_ref == 0 {
            return None;
        }
        let si = live_existing(g, l.new_ref)?;
        let in_to = g.regions().slots.get(si).is_some_and(|s| s.zone == l.to);
        in_to.then_some(si)
    }

    /// Stages a `Shuffle` of `seat`'s library of `len` cards (CR 701.24a, 800.4a).
    pub(super) fn shuffle<G: EmitStore + ?Sized, C: ChanceSource>(
        &mut self,
        g: &mut G,
        src: &mut C,
        seat: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        // CR 800.4a, 101.3: a seat that left the game has no library to shuffle.
        if each::left(g, seat) {
            return Ok(());
        }
        let len = {
            let r = g.regions();
            zone::segment(r.order, r.zones, r.index, zone::library(seat as usize)).len()
        };
        let at = self.payload;
        if len > MAX_SHUFFLE {
            return Err(ExecError::Staging(pc));
        }
        let store = self.store_draw(g, src, pc)?;
        if store.is_none() {
            self.sync(g, src, pc)?;
        }
        let order = self
            .work
            .payload
            .get_mut(at..at + len)
            .ok_or(ExecError::Staging(pc))?;
        let next = if let Some(mut store) = store {
            store
                .shuffle(order)
                .map_err(|err| ExecError::Chance { pc, err })?;
            Some(store.state)
        } else {
            // The order is drawn for the library's own seat, whoever acted
            // last (a tape names the seat whose library it orders).
            src.shuffle_for(seat, order)
                .map_err(|err| ExecError::Chance { pc, err })?;
            Self::after(src)
        };
        self.stage(Event::shuffle(0, seat, at as u32, C::FLAG), pc)?;
        self.commit(len, next);
        Ok(())
    }

    /// `SHUFFLE seat`: shuffles `seat`'s library (CR 701.24a, 800.4a).
    pub(super) fn shuffle_op<G: EmitStore + gx_view::derive::Source, C: ChanceSource>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        chance: &mut C,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: gx_view::derive::Buffer,
    {
        let Some(v) = self.val(routine, ins.args[0], pc, ins.op)? else {
            return Ok(());
        };
        let if_searched = v & 0x100 != 0;
        let s = Self::seat(g, v & !0x100, pc, ins.op)?;
        if each::left(g, s) {
            return Ok(());
        }
        // CR 101.2, 701.23a: a search-conditioned shuffle skips a player barred from searching.
        if if_searched
            && !gx_state::mutant::on("barred-search-still-shuffles")
            && self.cant(g, d, (s, gx_prog::player_rule::kind::CANT_SEARCH), pc)?
        {
            return Ok(());
        }
        // The order is drawn against the library as it is now; rows
        // staged before it in an open batch could change its length (F4).
        self.need_flush(pc)?;
        self.shuffle(g, chance, s, pc)
    }

    /// `TAP` / `UNTAP`: CR 701.26a taps an untapped permanent or untaps a
    /// tapped permanent on the battlefield (phased-out permanents ignored,
    /// CR 702.26b). The `Tap` names who taps it: the routine's controller, or no seat, which is
    /// the permanent's own controller, with `gx_prog::op::TAPPED_BY_ITS_CONTROLLER`.
    pub(super) fn tap_untap<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = ins.op;
        let Some(v) = self.val(routine, ins.args[0], pc, op)? else {
            return Ok(());
        };
        let Some(si) = live_existing(g, v) else {
            return Ok(());
        };
        let (inc, zn, st) = {
            let Some(s) = g.regions().slots.get(si) else {
                return Ok(());
            };
            (s.incarnation, s.zone, s.status)
        };
        let n = g.regions().n;
        let tapped = st & status::TAPPED != 0;
        // CR 701.26a: only an untapped permanent taps; only a tapped one untaps.
        let real = tapped == (op == Opcode::Untap);
        // CR 603.2e: a "becomes tapped" trigger needs a real change.
        let wrong = op == Opcode::Tap && gx_state::mutant::on("tap-ignores-tapped-state");
        if zn == zone::battlefield(n) && (real || wrong) {
            let ev = if op == Opcode::Tap {
                let obj = ObjRef {
                    slot: si as u16,
                    incarnation: inc,
                };
                let by_its_own = ins.args[1] == Arg::Imm(gx_prog::op::TAPPED_BY_ITS_CONTROLLER)
                    && !gx_state::mutant::on("another-players-tap-is-yours");
                let by = match self.ctx.slots.get(Ctx::Controller as usize) {
                    Some(&s) if !by_its_own => s as u8,
                    _ => gx_state::event::SEAT_NONE,
                };
                Event::tap(0, obj.to_u32()).with_seat(by)
            } else {
                // CR 122.1d: a stun counter is removed instead of untapping.
                let r = g.regions();
                let ev = r.slots.get(si).map_or_else(
                    || Event::untap(0, si as u32),
                    |s| crate::stun::untap_or_unstun(si as u16, r.counter_spill, s),
                );
                self.tie(ev)
            };
            self.stage(ev, pc)?;
        }
        Ok(())
    }

    /// `REMOVE_DAMAGE obj, n`: clears up to `n` marked damage from `obj`
    /// (phased-out permanents ignored, CR 702.26b).
    pub(super) fn remove_damage<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = ins.op;
        let (Some(o), Some(raw_n)) = (
            self.val(routine, ins.args[0], pc, op)?,
            self.val(routine, ins.args[1], pc, op)?,
        ) else {
            return Ok(());
        };
        let Some(si) = live_existing(g, o) else {
            return Ok(());
        };
        let n = amount(raw_n);
        let have = g.regions().slots.get(si).map_or(0, |s| s.damage as u32);
        // Removing no damage (or a negative amount, CR 107.1b) is nothing.
        if have == 0 || n == 0 {
            return Ok(());
        }
        // `ClearDamage` b: the amount removed, 0 for all (F18).
        let b = if gx_state::mutant::on("heal-removes-all") {
            0
        } else if n < have {
            // Engine point `heal-removes-one-more` (CR 701.69a).
            n + u32::from(gx_state::mutant::on("heal-removes-one-more"))
        } else if gx_state::mutant::on("heal-overheal-removes-nothing") {
            return Ok(());
        } else if gx_state::mutant::on("heal-all-leaves-one") {
            have - 1
        } else {
            0
        };
        self.stage(Event::new(K::ClearDamage, 0).with_a(o).with_b(b), pc)
    }
}
