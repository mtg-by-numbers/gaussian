//! `gx-core::exec` `FORETELL` (CR 702.143a, 116.2h, 406.3a): foretell's
//! special action exiles the card from its owner's hand face down.
//!
//! `FORETELL obj`: when `obj` is a card in its owner's hand, one batch: the
//! `ZoneMove` to exile, `TurnFaceDown` on the new object (only its owner
//! may look at it, CR 406.3a, 702.143a), and a `LinkSet` of
//! `marks::link::FORETOLD` on it, valued `owner | turn << 3`
//! ([`crate::control::cast::origin::foretell::value`]): the seat that may
//! cast it and the turn it was foretold in, so the cast waits for a later
//! turn (CR 702.143a). The new object is the next incarnation of the slot
//! (the hideaway pattern). A card no longer in its owner's hand (it left
//! while the {2} was paid) does nothing.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.
//!
//! Cost: none until the op runs; then three staged rows.

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::super::{Exec, ExecError};
use super::At;
use crate::control::cast::origin::foretell;
use crate::marks::link::FORETOLD;

impl Exec<'_> {
    /// `FORETELL obj`.
    pub(super) fn foretell_step<G: EmitStore + ?Sized>(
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
        let (owner, turn, exile) = {
            let rg = g.regions();
            let Some(s) = rg.slots.get(usize::from(r.slot)) else {
                return Ok(());
            };
            if s.incarnation != r.incarnation || s.zone != zone::hand(usize::from(s.owner())) {
                return Ok(());
            }
            (s.owner(), rg.turn_plan.turn_no, zone::exile(rg.n))
        };
        self.need_flush(pc)?;
        let after = ObjRef {
            slot: r.slot,
            incarnation: zone::next_incarnation(r.incarnation),
        };
        self.stage(
            Event::zone_move(0, o, pack_dest(exile, Pos::Top), Cause::Exile),
            pc,
        )?;
        // The wrong engine (scoped point `ForetoldFaceUp`) exiles it face up.
        if !gx_state::mutant::on("foretold-face-up") {
            self.stage(
                Event::new(K::TurnFaceDown, 0)
                    .with_a(after.to_u32())
                    .with_cause(0),
                pc,
            )?;
        }
        self.stage(
            Event::new(K::LinkSet, 0)
                .with_a(after.to_u32())
                .with_b(u32::from(FORETOLD) | u32::from(foretell::value(owner, turn)) << 16),
            pc,
        )?;
        Ok(())
    }
}
