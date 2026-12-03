//! `gx-scenario::run::engine::mutant::mana`: mutations for mana abilities
//! and mana pools (w7-mana; CR 106.1, 106.4, 500.4). Each is a wrong engine:
//! flexible-source choice errors, mana-ability flag errors, or pools that fail
//! to empty when a step ends. A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use gx_state::event::facet;

group! {
    Mana;
    /// No flexible source; each counts its first ability (CR 106.1).
    FlexCountsFirstOnly,
    /// Multi-unit alternative sources count only their first ability (CR 601.2g).
    MultiAltCountsFirstOnly,
    /// A `mana-choice` source has one ability adding every colour (CR 106.1).
    FlexPaysTwice,
    /// No ability is a mana ability: the 605.1a bit reads clear, so none
    /// pays during a cast (CR 605.3a, 601.2g).
    ManaBitIgnored,
    /// Every ability is a mana ability: one that moves a library card
    /// resolves at once, with no stack (CR 605.1a, 602.2a).
    AbilityWithoutStack,
    /// Unspent mana stays in each seat's pool when a step ends (CR 106.4, 500.4).
    PoolKeptBetweenSteps,
    /// A unit of subtype-restricted mana carries no restriction, so it pays
    /// any spell (CR 106.6).
    SubtypeManaPaysAnything,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ManaBitIgnored, &["605.3a", "601.2g"]),
    (M::AbilityWithoutStack, &["605.1a", "602.2a"]),
    (M::FlexCountsFirstOnly, &["106.1"]),
    (M::FlexPaysTwice, &["106.1"]),
    (M::PoolKeptBetweenSteps, &["106.4", "500.4"]),
];

/// This group's claim-scoped wrong engines: only a scenario whose stem is
/// named is run on the mutation, because the ids it names are also claimed by
/// scenarios that do not use the word it breaks (the powerstone token's
/// card-type restriction).
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::SubtypeManaPaysAnything,
        &["106.6"],
        &["mana-spent-only-on-a-subtype-spell"],
    ),
    (
        M::MultiAltCountsFirstOnly,
        &["601.2g"],
        &["multi-unit-alternatives-pay-a-cast"],
    ),
];

impl<G: Layout> Game<G> {
    /// Snapshots each seat's `mana_pool` before an action, only under
    /// [`Mutation::PoolKeptBetweenSteps`].
    pub(super) fn mana_before(&mut self) -> Vec<[u8; 64]> {
        if self.mutation != Mutation::PoolKeptBetweenSteps {
            return Vec::new();
        }
        let n = self.seats as usize;
        self.g
            .regions()
            .seats
            .iter()
            .take(n)
            .map(|s| s.mana_pool)
            .collect()
    }

    /// Restores the snapshotted `mana_pool` words when the action crossed a
    /// step boundary (`turn_plan.step_no` changed; CR 106.4, 500.4 broken).
    pub(super) fn mana_after(&mut self, b: &Before) {
        if self.mutation != Mutation::PoolKeptBetweenSteps || b.mana_pools.is_empty() {
            return;
        }
        if self.g.regions().turn_plan.step_no == b.step_no {
            return;
        }
        let mut restored = 0u8;
        {
            let r = self.g.regions();
            for (seat, saved) in b.mana_pools.iter().enumerate() {
                if saved.iter().any(|&v| v != 0)
                    && let Some(s) = r.seats.get_mut(seat)
                    && s.mana_pool != *saved
                {
                    s.mana_pool = *saved;
                    restored |= 1 << seat;
                }
            }
        }
        for seat in 0..self.seats {
            if restored & (1 << seat) != 0 {
                self.touched(None, Some(usize::from(seat)), facet::POOL);
            }
        }
    }
}
