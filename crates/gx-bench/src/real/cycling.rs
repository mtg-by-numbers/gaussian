//! `gx-bench::real::cycling`: the real-card program's abilities that work from a hand (CR 702.29)
//! as `Program::has_hand_abilities` and `Program::hand_abilities` of [`super::RealBook`] read them.
//!
//! Built from each row's `Row.abilities` (`AbilityRow.zone`): a bit per ability
//! that a hand or a graveyard works, by [`gx_compile::cycling::hand_mask`].
//!
//! Cost: built once with the program; a read is one flag or vector index.

use gx_compile::layout::Row;

/// The hand abilities of every card, by card id - 1.
pub struct HandAbilities {
    by_card: Vec<u8>,
    any: bool,
    yard: bool,
}

impl HandAbilities {
    /// The hand abilities of `rows` (card id = index + 1).
    pub fn of(rows: &[Row]) -> Self {
        let by_card: Vec<u8> = rows
            .iter()
            .map(|r| gx_compile::cycling::hand_mask(&r.abilities))
            .collect();
        let any = by_card.iter().any(|&m| m != 0);
        let yard = rows
            .iter()
            .any(|r| gx_compile::cycling::graveyard_any(&r.abilities));
        Self { by_card, any, yard }
    }

    /// Whether some card has one (`Program::has_hand_abilities`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// Whether some card has one its owner's graveyard works
    /// (`Program::has_graveyard_abilities`, CR 702.84a).
    pub fn yard(&self) -> bool {
        self.yard
    }

    /// The hand abilities of card id `card`, a bit per ability index
    /// (`Program::hand_abilities`).
    pub fn of_card(&self, card: u16) -> u8 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .copied()
            .unwrap_or(0)
    }
}
