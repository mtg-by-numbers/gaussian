//! Cards held off by their identity: a card known to play wrong is off, and none of its abilities can be
//! named as the reason, because what the card data says of each is read right.
//!
//! One table, [`HELD`]: the Oracle id and the refusal, which names the issue. The change that cures a card
//! deletes its line; the last line to go takes this file with it.
//!
//! [`DATA`], issue #7716: the card data of this release says something else than the card, so the reading of
//! it plays wrong. The next release says it right, and the change that pins it deletes these lines.
//! `a77b5be2` gains life when its controller chose to destroy a creature, though none was destroyed
//! (CR 608.2c, 702.12b); `e469bb22` gives its keywords for no mana of the colour at all (CR 608.2c).
//! `99f4a22a` keeps the old creature types, and `d08b8dd6` the old card type, where the new one replaces it
//! (CR 205.1a). `490a8045` puts the found card that was not cast on the bottom, and it stays in exile
//! (CR 608.2c).
//!
//! `03dc8820`, issue #7729: the player who casts it orders the cards it puts on top of a library (CR 101.1),
//! and the engine asks their owner. Off until the card data that says so is pinned.
//!
//! The other lines name an issue of the engine or of the compiler that is open: the card plays wrong in the
//! case the issue shows.

/// The refusal of a card whose data says something else than the card.
const DATA: &str = "card data:the release says something else than the card (#7716)";

/// Each card held off and its refusal.
const HELD: &[(&str, &str)] = &[
    (
        "03dc8820-ec10-42c1-8200-d323cfcbf2b0",
        "card data:who orders the cards put into a library (#7729)",
    ),
    ("490a8045-e160-4ccf-a05e-658ad2b7ac2d", DATA),
    ("99f4a22a-ba33-43f0-bc58-9df8388706cd", DATA),
    (
        "a0c956dc-d7de-4f11-b76f-7537fbee1731",
        "engine:an emblem that names the chosen creature type (#7742)",
    ),
    ("a77b5be2-f361-4135-ba25-670a74d268ac", DATA),
    (
        "c207aaee-0b67-4520-ad02-2c289228be2a",
        "engine:a spliced choice from hand with a delayed sacrifice (#7743)",
    ),
    (
        "cfc9a2f9-92fa-4608-b98d-f9763c89fc40",
        "engine:the activated ability of an emblem (#7744)",
    ),
    ("d08b8dd6-3a44-4e86-8ce8-2d0a014a9aa8", DATA),
    ("e469bb22-57f1-4555-b3c0-9ea108e6cc12", DATA),
];

/// Refuses the card with this Oracle id if it is held off.
pub(super) fn check(id: &str) -> Result<(), super::Refusal> {
    match HELD.iter().find(|h| h.0 == id) {
        Some(h) => Err(h.1.into()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_held_off_refuses_by_its_reason_and_another_does_not() {
        for (id, why) in HELD {
            assert_eq!(check(id), Err((*why).into()));
        }
        assert_eq!(check("none"), Ok(()));
    }
}
