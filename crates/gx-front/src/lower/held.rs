//! Cards held off by their identity: none of their abilities can be named as the reason, because what the
//! card data says of each is read right. A card known to be wrong is off.
//!
//! [`DATA_SAYS_LESS`], issue #7716: the card data of this release says something else than the card, so the reading of it
//! plays wrong. The next release says it right; the change that pins it deletes the list.
//!
//! [`TARGET_ASKED_LATE`], issue #7714 (CR 601.2c, 602.2b, 603.2, 702.21a): the engine asks "becomes the
//! target" and ward once a spell or ability is paid for, and the rules ask as its targets are chosen. A
//! cost that takes away what has or gives such a trigger, or what its filter reads, then loses the trigger.
//! The fix deletes the list. The last list to go takes this file with it.

/// The refusal of each card of [`TARGET_ASKED_LATE`].
const REFUSAL: &str = "engine:becomes the target is asked after the costs (#7714)";

/// The cards on which that shows: the trigger is given by another permanent or under a condition, or reads
/// what a cost can change.
const TARGET_ASKED_LATE: [&str; 18] = [
    "06a6130f-f27b-4db0-915d-decd9a7d3c15",
    "1098ff82-8cad-4283-8493-5492f12ea200",
    "2692dd66-c200-4d0b-9427-30deaa2342ab",
    "2c34949d-0765-455d-9ef4-81bc162b48d9",
    "3c3067c4-0ae0-4c6a-9174-e3c981a20235",
    "3e50d4c9-343b-42e7-b777-9d479e97e776",
    "42bbef66-967b-4922-8b2e-e57d1b8244bb",
    "44e8d51e-0885-49df-a77c-cf4a88e41bc1",
    "48a77c0c-a179-47f2-83b2-da80ba5448f9",
    "70b5eca0-c61b-4066-ae5f-90948912c04e",
    "77661282-1c98-4f70-b617-c75633ab04c8",
    "7a0514d0-db8f-402d-abf1-cddda87405cf",
    "95892392-2ed3-4c1a-bbaa-4083f526769c",
    "aa6c4079-72e1-4b2e-bd26-9399298c6105",
    "b76566a9-f998-4a20-b073-4b60862843c9",
    "e1b577ad-1488-43b5-83d9-e40bd60c74be",
    "e58a5631-dd00-4b1b-a2aa-2558bb0ff62f",
    "fbfd7f38-be9a-49bf-8769-79e1e7e8dfdc",
];

/// The refusal of each card of [`DATA_SAYS_LESS`].
const DATA_REFUSAL: &str = "card data:the release says something else than the card (#7716)";

/// Card data, cured by the new release. The first gains life when its controller chose to destroy a
/// creature, though none was destroyed (CR 608.2c, 702.12b). The second gives its keywords for no mana of
/// the colour at all (CR 608.2c).
const DATA_SAYS_LESS: [&str; 2] = [
    "a77b5be2-f361-4135-ba25-670a74d268ac",
    "e469bb22-57f1-4555-b3c0-9ea108e6cc12",
];

/// Refuses the card with this Oracle id if it is held off.
pub(super) fn check(id: &str) -> Result<(), super::Refusal> {
    if TARGET_ASKED_LATE.contains(&id) {
        return Err(REFUSAL.into());
    }
    if DATA_SAYS_LESS.contains(&id) {
        return Err(DATA_REFUSAL.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_held_off_refuses_by_name_and_another_does_not() {
        for id in TARGET_ASKED_LATE {
            assert_eq!(check(id), Err(REFUSAL.into()));
        }
        for id in DATA_SAYS_LESS {
            assert_eq!(check(id), Err(DATA_REFUSAL.into()));
        }
        assert_eq!(check("none"), Ok(()));
    }
}
