//! `gx-scenario::run::engine::mutant::r6_mid`: the wrong engines of the rules
//! chunk 6 (middle part: CR 400.5). Each breaks one mechanism of the store
//! (its `HOMES` row), scoped to the scenarios that prove it.

use super::super::{Game, Layout};
use super::hooks::Hooks;
use crate::run::Refusal;
use gx_state::zone;
use std::any::Any;

group! {
    R6Mid;
    /// A draw leaves the library rearranged: the card that was second from
    /// the top goes to the bottom, though no rule or effect orders the library
    /// (CR 400.5 broken).
    DrawRotatesLibrary,
}

/// This group declares no rule-wide row: each wrong engine is scoped.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each
/// must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] =
    &[(M::DrawRotatesLibrary, &["400.5"], &["draw-takes-the-top-card"])];

/// The module (or mechanism) each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[(M::DrawRotatesLibrary, "gx-state::zone")];

/// The snapshot and hook plan of one of this group's wrong engines
/// (`HookPlan::of`): the `after` hook with the slot snapshot.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

impl Hooks for M {
    /// CR 400.5 broken: after a card left a library, the new top card goes
    /// to the bottom.
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if !matches!(self, M::DrawRotatesLibrary) {
            return Ok(());
        }
        for seat in 0..g.n() {
            let lib = zone::library(seat);
            let left = b.slots.iter().enumerate().any(|(si, old)| {
                old.zone == lib && g.g.regions().slots.get(si).is_some_and(|s| s.zone != lib)
            });
            let top = {
                let r = g.g.regions();
                zone::segment(r.order, r.zones, r.index, lib).first().copied()
            };
            if let (true, Some(slot)) = (left, top) {
                g.move_slot_dirty(slot as usize, lib, lib, zone::Pos::Bottom)?;
            }
        }
        Ok(())
    }
}
