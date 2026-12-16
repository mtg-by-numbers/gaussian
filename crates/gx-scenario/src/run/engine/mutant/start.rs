//! `gx-scenario::run::engine::mutant::start`: the mutations of the start of the game (CR 103.1, 103.3, 103.5).
//! A fixture, never a game.

use super::super::{Game, Layout};
use super::Mutation;
use gx_state::zone;

group! {
    Start;
    /// The starting seat is the one after the seat the tape picks (CR 103.1).
    StartingSeatIsNextSeat,
    /// The libraries are not shuffled at the start: no shuffle result is read (CR 103.3).
    ShuffleSkipped,
    /// Each opening hand is one card short (CR 103.5).
    DealShort,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::StartingSeatIsNextSeat, &["103.1"]),
    (M::ShuffleSkipped, &["103.3"]),
    (M::DealShort, &["103.5"]),
];

impl<G: crate::run::engine::Layout> crate::run::engine::Game<G> {
    /// A `[setup]` tape result as the mutation reads it.
    pub(in crate::run::engine) fn mutate_tape(
        &self,
        t: &crate::dsl::TapeEntry,
    ) -> crate::dsl::TapeEntry {
        use crate::dsl::{Seat, TapeEntry};
        match (self.mutation, t) {
            (super::Mutation::StartingSeatIsNextSeat, TapeEntry::Seating(s)) if self.seats > 0 => {
                TapeEntry::Seating(Seat((s.0 + 1) % self.seats))
            }
            // `cr_401_order::RandomBottomInOrder`: each random pick is the first
            // card left, so a random order is the top-down one (CR 401.4).
            (super::Mutation::RandomBottomInOrder, TapeEntry::Pick { bound, .. }) => {
                TapeEntry::Pick {
                    bound: *bound,
                    value: 0,
                }
            }
            _ => t.clone(),
        }
    }
}

impl<G: Layout> Game<G> {
    /// Breaks the deal after `control::game` dealt (CR 103.5).
    pub(in crate::run::engine) fn mutate_deal(
        &mut self,
        sc: &crate::dsl::Scenario,
    ) -> Result<(), crate::run::Refusal> {
        self.mutate_deal_1xx(sc)?;
        if self.mutation != Mutation::DealShort {
            return Ok(());
        }
        for s in 0..self.seats as usize {
            let slot = {
                let r = self.g.regions();
                zone::segment(r.order, r.zones, r.index, zone::hand(s))
                    .first()
                    .copied()
            };
            let Some(slot) = slot else {
                continue;
            };
            self.move_slot_dirty(slot as usize, zone::hand(s), zone::library(s), zone::Pos::Top)?;
        }
        Ok(())
    }
}
