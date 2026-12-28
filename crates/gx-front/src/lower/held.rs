//! Cards held off by their identity: a card known to play wrong is off, and none of its abilities can be
//! named as the reason, because what the card data says of each is read right.
//!
//! One table, [`HELD`]: the Oracle id and the refusal, which names the issue. The change that cures a card
//! deletes its line; an empty table refuses nothing.
//!
//! [`DATA`], issue #7716: the card data of this release says something else than the card, so the reading of
//! it plays wrong. `5f1e9098` exiles an artifact spell too, and it exiles an instant or a sorcery only
//! (CR 614.1a).
//! `3c0fe71c` gives an ability whose "if" stands after its event, and the data tests it only as the ability
//! resolves, so it would trigger with the condition false (CR 603.4).
//! `de96ef93` draws at the beginning of the upkeep of the next turn, and the data says of the next upkeep,
//! which can be one that an effect adds to this turn (CR 500.10, 603.7b).
//!
//! `8ca4ca66` must choose both of its modes when it was kicked; with a legal target for only one of them the
//! rules do not say whether that one is chosen or the ability is removed (CR 603.3c, 603.3d).
//!
//! `faffc9fb` has "any number of target" in one mode of a triggered ability, which lowers to five places, so
//! a sixth legal target would be refused (CR 601.2c). Off until such a mode's word is a run word
//! (`modeword::run_mode`).
//!
//! `77807103` puts one of two counters on a target by what the target is. A target that is both gets both
//! counters in one event (CR 608.2f), and the card data has two conditions, as it has for two sentences,
//! so two events would come of it (issue #7900). Off until the data has one instruction for both counters.
//!
//! `4627691c` lets no other Aura enchant its land. An Aura spell that targets the land still enters and is
//! put away at the next check, so its "enters" ability triggers; it has to go from the stack to the
//! graveyard (CR 303.4g). Off until the entry of an Aura spell asks what an entry by an effect asks.
//!
//! `b187aeeb` has the controller of a source draw cards in place of its damage. A mana ability can deal that
//! damage while a cost is paid (CR 605.3b, 615.5), and what stands in place of such a draw may need a routine
//! or an answer, which nothing can give there: the game stops. Off until a draw in a payment can be replaced.

/// The refusal of a card whose data says something else than the card.
const DATA: &str = "card data:the release says something else than the card (#7716)";

/// The refusal of a card with a mode whose target word stops at fewer targets than are legal.
const MODE_WORD: &str = "shape:any number of targets in a triggered mode";

/// The refusal of a card whose one sentence the data gives as two instructions.
const ONE_SENTENCE: &str = "card data:two counters of one sentence as two instructions (#7900)";

/// The refusal of a card that keeps other Auras off, which an Aura spell does not ask yet.
const AURA_SPELL: &str =
    "engine:an Aura spell enters attached to what can't be enchanted (CR 303.4g)";

/// The refusal of a card whose damage becomes draws, also while a cost is paid.
const DRAWS_IN_A_PAYMENT: &str =
    "engine:damage replaced by draws while a cost is paid (CR 605.3b, 615.5)";

/// Each card held off and its refusal.
const HELD: &[(&str, &str)] = &[
    (
        "8ca4ca66-30b1-4074-a2e3-545b7682381b",
        "rules:choose both with one legal mode: the rules do not say (CR 603.3c, 603.3d)",
    ),
    ("3c0fe71c-bee1-41d3-aeb5-1723028eedde", DATA),
    ("5f1e9098-f554-4505-974b-cef4b4b7b23d", DATA),
    ("4627691c-4ed4-4add-9cc3-2e019be2f9fd", AURA_SPELL),
    ("de96ef93-a2e0-409d-9d25-fcb2405039b5", DATA),
    ("faffc9fb-32b3-4015-8c3f-e6b45002c050", MODE_WORD),
    ("77807103-bcd5-479f-bedd-f5d97aa6d3d2", ONE_SENTENCE),
    ("b187aeeb-5cf5-4b73-a3ef-f39188d2ba33", DRAWS_IN_A_PAYMENT),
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
