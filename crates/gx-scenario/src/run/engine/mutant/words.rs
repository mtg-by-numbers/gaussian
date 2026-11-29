//! `gx-scenario::run::engine::mutant::words`: mutations for the card-table
//! words of scen-words (gx-5ce1): activated-ability cost parts and timing,
//! targets of activated and triggered abilities, subtypes and layer-4
//! subtype statics, "player or planeswalker", what a target word means
//! and "each opponent". Most are the card table read wrongly
//! (`program::words`); `PaidToExile` breaks the store after an
//! action and `CostChoiceIgnored` misreads a cost choice. A
//! fixture, never a game.

use super::super::{Game, Layout, refused};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_state::event::facet;
use gx_state::zone::{self, Pos};

family! {
    Words;
    /// The card table drops every cost part past mana and `{T}` (CR 602.2b).
    CostLegsDropped,
    /// The card table drops life payments (CR 119.4).
    LifeFree,
    /// A permanent sacrificed or a card discarded goes to exile, not its
    /// owner's graveyard (CR 701.21, 701.21a, 701.9, 701.9a).
    PaidToExile,
    /// A cost choice takes another candidate than the one chosen (CR 701.9b).
    CostChoiceIgnored,
    /// The card table's "only as a sorcery" abilities have instant timing (CR 602.5d).
    ActivateAnyTime,
    /// The card table drops activated abilities' targets (CR 115.1c).
    AbilityTargetsDropped,
    /// The card table drops triggered abilities' targets: a trigger with
    /// no legal target is put on the stack anyway (CR 115.1d, 603.3d).
    TriggerTargetsDropped,
    /// The card table's faces have no subtypes (CR 205.3a).
    FaceSubtypesDropped,
    /// The card table's layer-4 subtype statics apply nothing (CR 613.1d).
    SubtypeEffectsDropped,
    /// An ability never targets its own source, as if it were the ability
    /// itself (CR 115.5).
    SourceNeverTarget,
    /// "Any target" and "player or planeswalker" read as a player only (CR 115.4).
    AnyTargetPlayersOnly,
    /// A card-type target word also finds cards outside the battlefield (CR 115.2, 109.2).
    TargetZonesWidened,
    /// "Each opponent" reads as each player (CR 102.2).
    OpponentsAreEveryone,
    /// A target filter's context patch is dropped: "you control" holds for
    /// any controller (CR 109.5).
    FilterPatchIgnored,
    /// A target filter's residual atoms are dropped: "with power 2 or less"
    /// holds for any power (CR 115.1).
    FilterResidualIgnored,
    /// A spell's stack target is offered a candidate besides the other
    /// objects on the stack, as if the spell were a legal target for
    /// itself: cast alone it is castable, and with another spell on the
    /// stack it has two candidates (CR 115.5). The scenario crate cannot
    /// reach `gx-core`'s own self check, so the extra candidate is the
    /// seats, which a `target spell` spec never takes.
    SpellTargetsItself,
}

/// This family's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::FilterPatchIgnored, &["109.5"]),
    (M::FilterResidualIgnored, &["115.1"]),
    (M::CostLegsDropped, &["602.2b"]),
    (M::LifeFree, &["119.4"]),
    (M::PaidToExile, &["701.21", "701.21a", "701.9", "701.9a"]),
    (M::CostChoiceIgnored, &["701.9b"]),
    (M::ActivateAnyTime, &["602.5d"]),
    (M::AbilityTargetsDropped, &["115.1c"]),
    (M::TriggerTargetsDropped, &["115.1d", "603.3d"]),
    (M::FaceSubtypesDropped, &["205.3a"]),
    (M::SubtypeEffectsDropped, &["613.1d"]),
    (M::SourceNeverTarget, &["115.5"]),
    (M::AnyTargetPlayersOnly, &["115.4"]),
    (M::TargetZonesWidened, &["115.2", "109.2"]),
    (M::OpponentsAreEveryone, &["102.2"]),
    (M::FilterPatchIgnored, &["108.3", "110.2"]),
    // fx8-after-w7-static (REVIEW-328 F1).
    (M::SpellTargetsItself, &["115.5"]),
];


impl<G: Layout> Game<G> {
    /// After a decision verb, under `PaidToExile`, every object that
    /// left the battlefield or a hand for a graveyard goes on to exile.
    pub(super) fn words_after(&mut self, b: &Before) -> Result<(), Refusal> {
        if self.mutation != Mutation::PaidToExile || !b.decided {
            return Ok(());
        }
        let n = self.n();
        let seats = self.seats as usize;
        for (i, old) in b.slots.iter().enumerate() {
            let mut r = self.g.regions();
            let Some(z) = r.slots.get(i).map(|s| s.zone) else {
                continue;
            };
            let from =
                old.zone == zone::battlefield(n) || (0..seats).any(|s| old.zone == zone::hand(s));
            let to_gy = (0..seats).any(|s| z == zone::graveyard(s));
            if from && to_gy {
                r.parts()
                    .move_slot(i as u16, z, zone::exile(n), Pos::Top)
                    .map_err(|e| refused(format!("{e:?}")))?;
                // The move is outside `emit`: dirty what it changed (REVIEW-328 F13).
                self.touched(Some(i), None, facet::ZONE | facet::INCARNATION);
            }
        }
        Ok(())
    }
}
