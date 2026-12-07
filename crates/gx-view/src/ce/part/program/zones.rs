//! Abilities that work outside the battlefield (CR 113.6, 603.6; 08 "Triggers").
//!
//! A group of `Program`'s methods, assembled into the one trait body by
//! `part.rs` (`program.rs` explains the scheme). A lane adding a method in this
//! area adds it here with a neutral default body, plus one forward line in
//! `part/forward.rs`.

macro_rules! items {
    () => {
        /// Whether some face has a hand or graveyard ability ([`hand_abilities`](Self::hand_abilities));
        /// the hand is not walked when false (CR 702.29). False by default.
        fn has_hand_abilities(&self) -> bool {
            false
        }
        /// Whether some ability is `Ability::any_player` (CR 602.2). False by default.
        fn has_any_player_abilities(&self) -> bool {
            false
        }
        /// The abilities of face `face` of card `card` that work from a zone other
        /// than the battlefield, a bit per ability index: a hand (row `zone` 1, CR
        /// 702.29) or its owner's graveyard (row `zone` 2, CR 702.84a). 0 by default.
        fn hand_abilities(&self, _: u16, _: u8) -> u8 {
            0
        }
        /// Printed ability kinds of a face in any zone (`atom::printed` bits, CR 702.29b, 702.77b). 0 by default.
        fn printed_abilities(&self, _: u16, _: u8) -> u8 {
            0
        }
        /// Whether some face has a graveyard ability (`hand_abilities` row `zone` 2, CR 702.84a). False by default.
        fn has_graveyard_abilities(&self) -> bool {
            false
        }
        /// Whether some trigger works from its owner's graveyard (CR 113.6b;
        /// [`trigger_zone`](Self::trigger_zone) 2). False by default.
        fn has_graveyard_triggers(&self) -> bool {
            false
        }
        /// The zone trigger `i` of `(card, face)` works from: 0, the battlefield,
        /// or 2, its owner's graveyard (CR 113.6b). 0 by default.
        fn trigger_zone(&self, card: u16, face: u8, i: u8) -> u8 {
            let _ = (card, face, i);
            0
        }
    };
}

pub(in crate::ce::part) use items;
