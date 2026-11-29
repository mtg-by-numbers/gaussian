//! `gx-scenario::run::engine::mutant::words`: mutations for the card-table
//! words of scen-words (gx-5ce1): activated-ability cost parts and timing,
//! targets of activated and triggered abilities, subtypes and layer-4
//! subtype statics, "player or planeswalker", what a target word means
//! and "each opponent". Most are the card table read wrongly
//! (`program::words`); [`Word::PaidToExile`] breaks the store after an
//! action and [`Word::CostChoiceIgnored`] misreads a cost choice. A
//! fixture, never a game.

use super::super::{Game, Layout, refused};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_state::zone::{self, Pos};

/// One wrong engine for the scen-words rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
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
}

impl Mutation {
    /// Whether this is the scen-words mutation `w`.
    pub(in crate::run::engine) fn is(self, w: Word) -> bool {
        self == Mutation::Words(w)
    }
}

impl<G: Layout> Game<G> {
    /// After a decision verb, under [`Word::PaidToExile`], every object that
    /// left the battlefield or a hand for a graveyard goes on to exile.
    pub(super) fn words_after(&mut self, b: &Before) -> Result<(), Refusal> {
        if !self.mutation.is(Word::PaidToExile) || !b.decided {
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
            }
        }
        Ok(())
    }
}
