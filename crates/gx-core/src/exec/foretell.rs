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
//! `PLOT obj` (CR 702.170a, 116.2k): the same batch for plot's special
//! action, face up (no `TurnFaceDown`), the mark `marks::link::PLOTTED` with
//! the same value packing, so the plotted card's cast waits for a later turn
//! (CR 702.170d; `control::cast::origin::plot`).
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.
//!
//! Cost: none until the op runs; then three staged rows (two for `PLOT`).

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::super::{Exec, ExecError};
use super::At;
use crate::control::cast::origin::foretell;
use crate::marks::link::{FORETOLD, PLOTTED};

impl Exec<'_> {
    /// `FORETELL obj`.
    pub(super) fn foretell_step<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        self.hand_exile_marked(g, at, FORETOLD)
    }

    /// `PLOT obj`.
    pub(super) fn plot_step<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        self.hand_exile_marked(g, at, PLOTTED)
    }

    /// Exiles the card `obj` names from its owner's hand, or library for `PLOTTED`, with the mark `link`
    /// valued `owner | turn << 3`, face down for `FORETOLD` only.
    fn hand_exile_marked<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
        link: u16,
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
            let own = usize::from(s.owner());
            // CR 702.170a: a card is plotted from the library where a rule says so.
            let there =
                s.zone == zone::hand(own) || link == PLOTTED && s.zone == zone::library(own);
            if s.incarnation != r.incarnation || !there {
                return Ok(());
            }
            (s.owner(), rg.turn_plan.turn_no, zone::exile(rg.n))
        };
        // The wrong engine (scoped point `PlotNotExiled`) leaves a plotted
        // card in its owner's hand.
        if link == PLOTTED && gx_state::mutant::on("plot-not-exiled") {
            return Ok(());
        }
        self.need_flush(pc)?;
        let after = ObjRef {
            slot: r.slot,
            incarnation: zone::next_incarnation(r.incarnation),
        };
        self.stage(
            Event::zone_move(0, o, pack_dest(exile, Pos::Top), Cause::Exile),
            pc,
        )?;
        // The wrong engine (scoped point `ForetoldFaceUp`) exiles it face up;
        // a plotted card is exiled face up (CR 702.170a).
        if link == FORETOLD && !gx_state::mutant::on("foretold-face-up") {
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
                .with_b(u32::from(link) | u32::from(foretell::value(owner, turn)) << 16),
            pc,
        )?;
        Ok(())
    }
}
