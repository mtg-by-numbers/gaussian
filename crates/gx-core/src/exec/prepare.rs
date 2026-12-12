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
    /// `DESIGNATE`/`UNDESIGNATE obj, OBJ_PREPARED` (module doc).
    pub(super) fn prepare<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        obj: u32,
        on: bool,
        pc: u16,
    ) -> Result<(), ExecError> {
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
        let des = u32::from(designation::PREPARED);
        if !on {
            if was {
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
        if (was && !again) || self.work.derive.prog.layout(card) != layout::PREPARE {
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
        self.stage(
            Event::zone_move(
                0,
                slot as u32 | u32::from(card) << 16,
                pack_dest(exile, Pos::Top),
                Cause::Create,
            )
            .with_b(u32::from(card) | 1 << 16 | u32::from(owner) << 24)
            .with_flags(CREATE_COPY),
            pc,
        )?;
        if self.open {
            self.create_floor = slot + 1;
        }
        let copy = ObjRef {
            slot: slot as u16,
            incarnation: zone::next_incarnation(inc),
        };
        self.stage(
            Event::new(K::LinkSet, 0)
                .with_a(copy.to_u32())
                .with_b(u32::from(PREPARED_COPY) | u32::from(tag(target.to_u32())) << 16),
            pc,
        )
    }
}
