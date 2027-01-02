//! `gx-core::exec` `AIRBEND` (CR 701.65a, 400.7, 608.2b): exile a permanent for
//! its owner to cast for {2}.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md)
//! ("Op catalogue") and [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md).
//!
//! `AIRBEND obj, #i`: when `obj` is a permanent or a spell (CR 405.1), one batch: the
//! `ZoneMove` to its owner's exile and a `LinkSet` on the new object (the next
//! incarnation of the slot, as `HIDEAWAY` marks it), which gives its owner
//! permission `i` of the routine (`Program::permit_made`): cast only, for {2}, while
//! it stays there. Several permanents (a set, CR 608.2f) are exiled in one batch,
//! each marked as above. An object that has left its zone is a new one or
//! gone, and nothing is exiled or marked (CR 608.2b).
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.
//!
//! Cost: none until the op runs; then two staged rows.

use gx_state::event::{EmitStore, Event};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::Source;

use super::super::{Exec, ExecError};
use super::At;

impl Exec<'_> {
    /// `AIRBEND obj, #i`.
    pub(super) fn airbend_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let [a, i, _] = ins.args;
        let Some(o) = self.val(at.routine, a, pc, ins.op)? else {
            return Ok(());
        };
        let r = ObjRef::from_u32(o);
        let (owner, exile) = {
            let rg = g.regions();
            let Some(s) = rg.slots.get(usize::from(r.slot)) else {
                return Ok(());
            };
            // CR 701.65a, 405.1: a permanent or a spell; a spell is exiled and not countered.
            let spell = s.zone == zone::stack(rg.n)
                && s.stack_source == 0
                // Scoped wrong engine (CR 701.65a): a spell stays on the stack.
                && !gx_state::mutant::on("airbend-spares-spells");
            if s.incarnation != r.incarnation || !(spell || s.zone == zone::battlefield(rg.n)) {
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
        let ev = self.permission(g, (after.to_u32(), owner), Self::imm(i), (pc, ins.op))?;
        self.stage(ev, pc)
    }
}
