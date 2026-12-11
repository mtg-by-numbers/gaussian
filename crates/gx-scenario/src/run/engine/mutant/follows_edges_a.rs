// group: FollowsEdgesA + HOMES + SCOPED + PLAN
//! `gx-scenario::run::engine::mutant::follows_edges_a`: edge mutants for
//! single-scenario or switch-off-only `follows` ids (issue #3481, PR 1:
//! CR 302.6, 400.3). Each mutant keeps the base rule active and breaks one
//! boundary of it, scoped to its real-Oracle scenario.

use super::Before;
use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_state::event::EventKind;
use gx_state::zone::{self, Pos, ZoneKind, status};
use std::any::Any;

group! {
    FollowsEdgesA;
    /// Starting any seat's turn clears summoning sickness for every seat's
    /// permanents, not only the active player's (CR 302.6 broken at the
    /// "their most recent turn" boundary).
    OpponentTurnClearsSickness,
    /// A borrowed permanent put into a library goes to its last controller's
    /// library instead of its owner's, while graveyard and hand moves still go
    /// to the owner's zones (CR 400.3 broken on the library destination edge).
    BorrowedLibraryToController,
}

/// No rule-wide rows: each edge mutant is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped edge mutants: CR ids and the scenario stems each kills on an
/// `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::OpponentTurnClearsSickness,
        &["302.6"],
        &["a-real-creatures-sickness-lasts-through-an-opponents-turn"],
    ),
    (
        M::BorrowedLibraryToController,
        &["400.3"],
        &["a-real-stolen-creature-returns-to-its-owners-graveyard-hand-or-library"],
    ),
];

/// The module each edge mutant breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    (M::OpponentTurnClearsSickness, "gx-view::chars"),
    (M::BorrowedLibraryToController, "gx-state::zone"),
];

/// Snapshot and hook plan (`HookPlan::of`): `Before.slots` and `Before.turns`
/// plus `Hooks::after`.
pub(super) const fn plan(_m: M) -> super::HookPlan {
    super::HookPlan::LANE
}

/// CR 302.6 edge broken: whenever a turn begins, every battlefield permanent
/// loses `status::SICK`, not only the active player's.
fn clear_all_sickness_on_turn_begin<G: Layout>(g: &mut Game<G>, b: &Before) {
    if g.log.of(EventKind::TurnBegin as u8) <= b.turns {
        return;
    }
    let bf = zone::battlefield(g.n());
    let sick: Vec<usize> = {
        let r = g.g.regions();
        r.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.zone == bf && s.status & status::SICK != 0)
            .map(|(i, _)| i)
            .collect()
    };
    for si in sick {
        g.write_slot(si, |s| s.status &= !status::SICK);
    }
}

/// CR 400.3 edge broken: a borrowed card moving from the battlefield to a
/// library goes to its last controller's library instead of its owner's;
/// graveyard and hand moves are left untouched.
fn borrowed_library_to_controller<G: Layout>(g: &mut Game<G>, b: &Before) -> Result<(), Refusal> {
    let n = g.n();
    let seats = g.seats as usize;
    let bf = zone::battlefield(n);
    for (i, old) in b.slots.iter().enumerate() {
        if old.zone != bf {
            continue;
        }
        let Some(now) = g.g.regions().slots.get(i).copied() else {
            continue;
        };
        if zone::kind(now.zone, n) != ZoneKind::Library {
            continue;
        }
        let ctl = usize::from(old.controller());
        if ctl >= seats || ctl == usize::from(now.owner()) || zone::library(ctl) == now.zone {
            continue;
        }
        g.move_slot_dirty(i, now.zone, zone::library(ctl), Pos::Top)?;
    }
    Ok(())
}

impl Hooks for M {
    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        match self {
            M::OpponentTurnClearsSickness => clear_all_sickness_on_turn_begin(g, b),
            M::BorrowedLibraryToController => borrowed_library_to_controller(g, b)?,
        }
        Ok(())
    }
}
