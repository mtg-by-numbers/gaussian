//! What the bots of the card games share as they answer a decision. A game that takes a mana ability that
//! costs mana to pay for that same ability never ends, so no bot has a rule of its own about it.

use gx_core::control::Topic;
use gx_core::legal::{class, class_of, operand};
use gx_state::store::d01_store_identity_zones::Slot;

use super::RealBook;

impl RealBook {
    /// Whether `code` is a mana ability with no mana cost.
    #[must_use]
    pub fn is_free_mana(&self, slots: &[Slot], code: u32) -> bool {
        let operand::Action::Mana { slot, ability } = operand::decode(code) else {
            return false;
        };
        slots
            .get(usize::from(slot))
            .and_then(|s| self.row(s.card))
            .and_then(|r| r.abilities.get(usize::from(ability)))
            .is_some_and(|a| a.cost == [0; 8])
    }

    /// The first answer of the yes or no in `codes` where a mana ability that costs mana is listed before
    /// it: a question with a cost lists mana abilities first, and that one may be activated again without
    /// end (CR 608.2g, 605.3a). `None` for every other decision.
    #[must_use]
    pub fn answer_past_mana(&self, slots: &[Slot], topic: Topic, codes: &[u32]) -> Option<usize> {
        let first = *codes.first()?;
        let costed = class_of(first) == class::MANA && !self.is_free_mana(slots, first);
        let answer = || codes.iter().position(|&x| class_of(x) == class::CHOOSE);
        (topic == Topic::YesNo && costed).then(answer)?
    }
}
