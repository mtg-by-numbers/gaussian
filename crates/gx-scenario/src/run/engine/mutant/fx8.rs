//! `gx-scenario::run::engine::mutant::fx8`: mutations for the fx8 combat and
//! cost fixes (gx-f802). Like the keyword mutations each reads the card
//! table wrongly, outside `emit`: a fixture, never a game.

use super::Mutation;
use gx_view::chars::kw;

impl Mutation {
    /// The keyword bits the card table drops under an fx8 mutation.
    pub(in crate::run::engine) fn fx8_keywords(self) -> u64 {
        match self {
            // A menace attacker is blocked by one creature as by any other
            // (CR 509.1c, 702.111b).
            Mutation::MenaceLoneBlock => kw::MENACE,
            _ => 0,
        }
    }
}
