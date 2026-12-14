//! `gx-core::exec` `DESIGNATE obj, OBJ_PREPARED` and `UNDESIGNATE obj,
//! OBJ_PREPARED` (CR 723.3, 723.3a, 723.3c, 707.10): a permanent becomes
//! prepared or stops being.
//!
//! Only a phased-in battlefield permanent whose card has a prepare spell (face 1
//! of a `layout::PREPARE` card, CR 723.1) gains the designation (723.3a); any
//! other target, and a permanent that is prepared already, changes nothing, so a
//! second "prepare" makes no second copy. The gain is one batch: the `Designate`
//! of the facts word's `PREPARED` bit, a copy of face 1 created in exile (`CREATE_COPY`,
//! CR 707.10; owned by the permanent's owner), and a `LinkSet` of
//! [`PREPARED_COPY`] on the copy, valued with the permanent's link tag
//! ([`crate::trigger::link::tag`]).
//!
//! The copy is not removed here: the state-based check of a copy off the stack
//! (704.5e, `control::sba::prepared`) spares exactly the copy that holds, and ceases
//! it at the next check once the permanent is gone, phased out or not prepared.
//!
//! Cost: none until the op runs; then four staged rows.

use gx_state::event::emit::CREATE_COPY;
use gx_state::event::{EmitStore, Event, EventKind as K, designation};
use gx_state::facts;
use gx_state::free_scan;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::layout;

use super::super::{Exec, ExecError, live_existing};
use crate::marks::link::PREPARED_COPY;
use crate::trigger::link::tag;

impl Exec<'_> {
    /// CR 723.2b, 707.2: the prepare spell is a copiable value, so the card to
    /// read for the live object `obj` is the copiable values' card, not the
    /// slot's; `None` when `obj` is not live.
    pub(super) fn copied_card<G, D>(
        &mut self,
        g: &mut G,
        d: &mut D,
        obj: u32,
        pc: u16,
    ) -> Result<Option<u16>, ExecError>
    where
        G: EmitStore + gx_view::derive::Source,
        D: gx_view::derive::Buffer,
    {
        let Some(si) = super::super::live(g, obj) else {
            return Ok(None);
        };
        self.work
            .derive
            .pull(&*g, d, gx_view::derive::ViewId::Chars)
            .map_err(super::super::derive_err(pc))?;
        Ok(gx_view::chars::get(&d.view(), si).map(|e| gx_view::ce::part::copy_val::card(e.copy)))
    }

    /// `DESIGNATE`/`UNDESIGNATE obj, OBJ_PREPARED` (module doc).
    pub(super) fn prepare<G, D>(
        &mut self,
        g: &mut G,
        d: &mut D,
        obj: u32,
        on: bool,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G: EmitStore + gx_view::derive::Source,
        D: gx_view::derive::Buffer,
    {
        let Some(si) = live_existing(g, obj) else {
            return Ok(());
        };
        let (target, card, owner, was, exile, free) = {
            let r = g.regions();
            let Some(s) = r.slots.get(si).filter(|s| s.zone == zone::battlefield(r.n)) else {
                return Ok(());
            };
            let floor = if self.open { self.create_floor } else { 0 };
            let free = free_scan::first_set_from(r.free, floor, r.slots.len());
            let t = ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            };
            let was = r
                .facts
                .get(si)
                .is_some_and(|&f| facts::get(f, facts::PREPARED) != 0);
            (t, s.card, s.owner(), was, zone::exile(r.n), free)
        };
        // CR 723.2b: the card whose prepare spell it has: the copied card for a copy.
        let copied = self.copied_card(g, d, obj, pc)?;
        // Engine point (CR 723.2b): the copiable values are ignored.
        let card = match copied {
            Some(c) if !gx_state::mutant::on("prepare-reads-slot-card") => c,
            _ => card,
        };
        let des = u32::from(designation::PREPARED);
        if !on {
            // Engine point (CR 723.3b): becoming unprepared changes nothing.
            if was && !gx_state::mutant::on("unprepare-keeps-designation") {
                self.stage(
                    Event::new(K::Undesignate, 0)
                        .with_a(target.to_u32())
                        .with_c(des),
                    pc,
                )?;
            }
            return Ok(());
        }
        let again = was && gx_state::mutant::on("prepared-twice-copies-twice");
        if (was && !again)
            || (self.work.derive.prog.layout(card) != layout::PREPARE
            // Engine point (CR 723.2a): any card counts as having a prepare spell.
            && !gx_state::mutant::on("prepare-spell-on-any-card"))
        {
            return Ok(());
        }
        let slot = free.ok_or(ExecError::Staging(pc))?;
        let inc = g
            .regions()
            .slots
            .get(slot)
            .map_or(0, |s: &Slot| s.incarnation);
        self.stage(
            Event::new(K::Designate, 0)
                .with_a(target.to_u32())
                .with_c(des),
            pc,
        )?;
        for ev in copy_rows(card, owner, target, (slot, inc), exile) {
            self.stage(ev, pc)?;
        }
        if self.open {
            self.create_floor = slot + 1;
        }
        Ok(())
    }

    /// CR 723.3c: a prepared permanent that phases in has a copy of its prepare
    /// spell again (the copy ceased as it phased out). Stages the copy's two
    /// rows when the permanent in slot `si` is prepared and no live copy is
    /// linked to it.
    pub(super) fn prepare_again<G, D>(
        &mut self,
        g: &mut G,
        d: &mut D,
        si: usize,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G: EmitStore + gx_view::derive::Source,
        D: gx_view::derive::Buffer,
    {
        let floor = if self.open { self.create_floor } else { 0 };
        // CR 723.2b: the card of the copiable values, read as `prepare` does.
        let obj = g.regions().slots.get(si).map(|s| {
            ObjRef {
                slot: si as u16,
                incarnation: s.incarnation,
            }
            .to_u32()
        });
        let card = match obj {
            Some(o) => self.copied_card(g, d, o, pc)?,
            None => None,
        };
        let Some((slot, rows)) = remake(g, si, floor, card) else {
            return Ok(());
        };
        for ev in rows {
            self.stage(ev, pc)?;
        }
        if self.open {
            self.create_floor = slot + 1;
        }
        Ok(())
    }
}

/// The two rows that make the copy of `card`'s prepare spell for the permanent
/// `target` in the free slot `slot` (whose incarnation is `inc` now): the copy
/// created in exile, owned by `owner`, and its [`PREPARED_COPY`] link.
pub(crate) fn copy_rows(
    card: u16,
    owner: u8,
    target: ObjRef,
    (slot, inc): (usize, u16),
    exile: u8,
) -> [Event; 2] {
    let copy = ObjRef {
        slot: slot as u16,
        incarnation: zone::next_incarnation(inc),
    };
    [
        Event::zone_move(
            0,
            slot as u32 | u32::from(card) << 16,
            pack_dest(exile, Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | 1 << 16 | u32::from(owner) << 24)
        .with_flags(CREATE_COPY),
        Event::new(K::LinkSet, 0)
            .with_a(copy.to_u32())
            .with_b(u32::from(PREPARED_COPY) | u32::from(tag(target.to_u32())) << 16),
    ]
}

/// The free slot at or after `floor` and the rows of a new copy for the
/// prepared permanent in slot `si`, phasing in with the batch, that has no live copy (CR 723.3c);
/// `None` when it needs none or no slot is free. `copied` is the card of its
/// copiable values (CR 723.2b); `None` reads the slot's card.
pub(crate) fn remake<G: EmitStore + ?Sized>(
    g: &mut G,
    si: usize,
    floor: usize,
    copied: Option<u16>,
) -> Option<(usize, [Event; 2])> {
    let r = g.regions();
    let s = r.slots.get(si)?;
    let prepared = r
        .facts
        .get(si)
        .is_some_and(|&f| facts::get(f, facts::PREPARED) != 0);
    // It is phasing in with the batch that asks, so it is still out now.
    if s.zone != zone::battlefield(r.n) || !prepared {
        return None;
    }
    let target = ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    };
    // Engine point (CR 723.3c, 723.2b): the copiable values are ignored.
    let card = copied
        .filter(|_| !gx_state::mutant::on("remake-reads-slot-card"))
        .unwrap_or(s.card);
    let (owner, exile) = (s.owner(), zone::exile(r.n));
    let want = tag(target.to_u32());
    let live = crate::marks::used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .filter(|rec| rec.link == PREPARED_COPY && rec.value == want)
        .any(|rec| {
            let o = ObjRef::from_u32(rec.owner);
            r.slots
                .get(usize::from(o.slot))
                .is_some_and(|c| c.incarnation == o.incarnation && c.zone == exile)
        });
    if live {
        return None;
    }
    let slot = free_scan::first_set_from(r.free, floor, r.slots.len())?;
    let inc = r.slots.get(slot).map_or(0, |x: &Slot| x.incarnation);
    Some((slot, copy_rows(card, owner, target, (slot, inc), exile)))
}
