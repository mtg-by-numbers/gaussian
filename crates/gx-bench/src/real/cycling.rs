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
    printed: Vec<u8>,
    any: bool,
    yard: bool,
    pub(super) exile: bool,
    given: bool,
    yard_triggers: bool,
    command_triggers: bool,
}

impl HandAbilities {
    /// The hand abilities of `rows` (card id = index + 1).
    pub fn of(rows: &[Row]) -> Self {
        let by_card: Vec<u8> = rows
            .iter()
            .map(|r| gx_compile::cycling::hand_mask(&r.abilities))
            .collect();
        let printed = rows.iter().map(gx_compile::cycling::printed_of).collect();
        let yard = rows
            .iter()
            .any(|r| gx_compile::cycling::graveyard_any(&r.abilities));
        let exile = rows
            .iter()
            .any(|r| gx_compile::cycling::exile_any(&r.abilities));
        let given = rows
            .iter()
            .any(|r| gx_compile::cycling::gives_hand(&r.abilities));
        // A granted row is in no card's own mask: the walk still runs.
        let any = yard || exile || given || by_card.iter().any(|&m| m != 0);
        let yard_triggers = rows.iter().any(|r| {
            r.triggers.iter().any(|t| {
                t.zone == gx_compile::cycling::GRAVEYARD || t.zone == gx_compile::cycling::EXILE
            })
        });
        let command_triggers = rows.iter().any(|r| {
            r.triggers.iter().any(|t| {
                t.zone == gx_compile::cycling::COMMAND_OR_BATTLEFIELD
                    || t.zone == gx_compile::cycling::COMMAND_ALONE
            })
        });
        Self {
            by_card,
            printed,
            any,
            yard,
            exile,
            given,
            yard_triggers,
            command_triggers,
        }
    }

    /// Whether some card has a trigger that works from its owner's graveyard or from exile
    /// (`Program::has_graveyard_triggers`, CR 113.6b).
    pub fn yard_triggers(&self) -> bool {
        self.yard_triggers
    }

    /// Whether some card has a trigger the command zone or the battlefield
    /// works (`Program::has_command_triggers`, CR 113.6b, 903.6).
    pub fn command_triggers(&self) -> bool {
        self.command_triggers
    }

    /// Whether some card has one, or some row works from a graveyard, a granted
    /// one too (`Program::has_hand_abilities`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// Whether some card has one its owner's graveyard works
    /// (`Program::has_graveyard_abilities`, CR 702.84a).
    pub fn yard(&self) -> bool {
        self.yard
    }

    /// Whether some card gives cards in a hand an ability that works there
    /// (`Program::gives_hand_abilities`, CR 702.29a, 113.10).
    pub fn given(&self) -> bool {
        self.given
    }

    /// The hand abilities of card id `card`, a bit per ability index
    /// (`Program::hand_abilities`).
    pub fn of_card(&self, card: u16) -> u8 {
        Self::at(&self.by_card, card)
    }

    /// The printed ability kinds of card id `card` (`Program::printed_abilities`).
    pub fn printed_of_card(&self, card: u16) -> u8 {
        Self::at(&self.printed, card)
    }

    fn at(v: &[u8], card: u16) -> u8 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| v.get(k))
            .copied()
            .unwrap_or(0)
    }
}
