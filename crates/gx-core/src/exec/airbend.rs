//! `gx-core::exec` `AIRBEND` (CR 701.65a, 400.7, 608.2b): exile a permanent for
//! its owner to cast for {2}.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md)
//! ("Op catalogue") and [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md).
//!
//! `AIRBEND obj`: when `obj` is a permanent on the battlefield, one batch: the
//! `ZoneMove` to its owner's exile and a `LinkSet` of `marks::link::EXILE_HELD`
//! on the new object (the next incarnation of the slot, as `HIDEAWAY` marks
//! it), valued
//! [`airbend_value`](crate::control::cast::origin::exile_permit::airbend_value):
//! the owner, cast only, paying {2}. Several permanents (a set, CR 608.2f) are
//! exiled in one batch, each marked as above. The permission has no window: the turn
//! sweep frees it when the card is no longer the object it marked (CR 611.2a,
//! 400.7). An object that has left the battlefield is a new one or gone, and
//! nothing is exiled or marked (CR 608.2b).
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.
//!
//! Cost: none until the op runs; then two staged rows.

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::super::{Exec, ExecError};
use super::At;
use crate::control::cast::origin::exile_permit::airbend_value;
use crate::marks::link::EXILE_HELD;

impl Exec<'_> {
    /// `AIRBEND obj`.
    pub(super) fn airbend_step<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let [a, _, _] = ins.args;
        let Some(o) = self.val(at.routine, a, pc, ins.op)? else {
            return Ok(());
        };
        let r = ObjRef::from_u32(o);
        let (owner, exile) = {
            let rg = g.regions();
            let Some(s) = rg.slots.get(usize::from(r.slot)) else {
                return Ok(());
            };
            if s.incarnation != r.incarnation || s.zone != zone::battlefield(rg.n) {
                return Ok(());
            }
            (s.owner(), zone::exile(rg.n))
        };
        let after = ObjRef {
            slot: r.slot,
            incarnation: zone::next_incarnation(r.incarnation),
        };
        self.stage(
            Event::zone_move(0, o, pack_dest(exile, Pos::Top), Cause::Exile),
            pc,
        )?;
        // Scoped wrong engine (CR 701.65a): a batch of several gets no permission.
        if self.open && gx_state::mutant::on("airbend-batch-no-permit") {
            return Ok(());
        }
        self.stage(
            Event::new(K::LinkSet, 0)
                .with_a(after.to_u32())
                .with_b(u32::from(EXILE_HELD) | u32::from(airbend_value(owner)) << 16),
            pc,
        )?;
        Ok(())
    }
}
