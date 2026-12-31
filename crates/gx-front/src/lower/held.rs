//! Cards held off by their identity: a card known to play wrong is off, and none of its abilities can be
//! named as the reason, because what the card data says of each is read right.
//!
//! One table, [`HELD`]: the Oracle id and the refusal, which names the issue. The change that cures a card
//! deletes its line; an empty table refuses nothing.
//!
//! [`DATA`], issue #7716: the card data of this release says something else than the card, so the reading of
//! it plays wrong. `3c0fe71c` gives an ability whose "if" stands after its event, and the data tests it only as the ability
//! resolves, so it would trigger with the condition false (CR 603.4).
//!
//! `8ca4ca66` must choose both of its modes when it was kicked; with a legal target for only one of them the
//! rules do not say whether that one is chosen or the ability is removed (CR 603.3c, 603.3d).
//!
//! `faffc9fb` has "any number of target" in one mode of a triggered ability, which lowers to five places, so
//! a sixth legal target would be refused (CR 601.2c). Off until such a mode's word is a run word
//! (`modeword::run_mode`).
//!
//! `b187aeeb` has the controller of a source draw cards in place of its damage, also of damage that a mana ability
//! deals while a cost is paid (CR 605.3b, 615.5), and `3246eff5` changes its controller there. Automatic payment
//! answers the questions that come up in the middle of it whoever is asked (CR 608.2d, 616.1). With `b187aeeb` a
//! player can also lose the game as the cost of an attack is paid (CR 104.3e, 508.1i), and the attack stays open.
//! Off until both are cured.
//!
//! `e7c5a568` returns a creature as an artifact of one subtype. The card data sets the card type and adds the
//! subtype, so an artifact creature keeps its own artifact types (CR 205.1a: the new one replaces them). Off
//! until a subtype beside a set card type is set too.
//!
//! `0727ce6a` deals its damage to its controller and to a target, which may be that player too. The card data
//! names the two as one union, whose members are each dealt the damage once. The rules do not say whether a
//! player named twice is dealt it once or twice (CR 120.3a, 608.2c). Off until that is known.
//!
//! `317ab0b3` clashes with the defending player. When that player has left the game before the ability resolves,
//! every player left would clash (CR 701.30b). Off until the clash is then its controller's alone.
//!
//! `74f4743b` spares a creature when its controller takes the damage. The card data deals that damage to the
//! controller of the ability. Off until it names the player who pays.
//!
//! `ec5dc165` puts counters on itself and then, if it did, its hand is discarded. Under a rule that no counters
//! can be put there it can't be done, and the hand stays (CR 118.12). Off until the test of an act asks that rule.
//!
//! `fd26127d` is shuffled into its owner's library, which is then revealed. After a token of it is gone nothing is
//! revealed, and the whole library should be (CR 111.7). Off until that reveal is done.
//!
//! `7d309b18` may put the card it exiled onto the battlefield. It asks also for an Aura that nothing can hold,
//! which can't be chosen (CR 608.2d). Off until that is tested before the question.
//!
//! `27e0948b`, `6316158c` and `fd06d110` give escape to spells with costs of their own that use the graveyard too:
//! delve, a cost that exiles cards or X cards, an additional cost with a choice. Off until what the rest of a cost
//! still needs is held back from every pick of the same cast (CR 118.3, 601.2h).
//!
//! `32af5f7b` and `1f57a9f1` ask for the mana that they made themselves. A unit in a pool says the name of what
//! made it and not which object, so two objects of that name with mana in one pool stop the game (CR 106.3).
//! A player keeps the new one of two copies while the mana of the old one is unspent (CR 704.5j). Off until a
//! unit tells the two apart.
//!
//! `01f29158` deals the damage it prevents back to its source. Two of them, of two players against each other, go
//! on without end (CR 104.4b, 733.4), each text inside the one before, and the engine stops where the game is a
//! draw. Off until a loop of replacement texts ends the game.
//!
//! `c3ef4311` and `fe4a9464` deal as much damage as they prevent. When the source has left and one such text
//! brings on another of the same source before it is over, the outer one no longer knows whose damage it deals
//! (CR 608.2h, 615.5). Off until a text that waits holds its own row.
//!
//! `9ffb5615` exiles X cards of the graveyard. The largest X offered counts a card that the mana of the same cost
//! needs too (CR 107.3a). Off until the search for the mana is asked.
//!
//! `52b88034` destroys a target of each opponent. A published note of 2014 passes over an opponent with nothing
//! legal; another card's, of 2018, removes such an ability (CR 603.3d). Off until the rules say which.
//!
//! `dcd97730` becomes a copy with a card type and subtypes that replace the copied object's types. The card data
//! omits the card-type replacement, so copying an artifact or enchantment creature retains its other card types
//! (CR 205.1a, 707.9b). Off until the card data sets the card type too.
//!
//! `b5585eb5` names the defending player of the creature it is attached to also when that creature isn't attacking.
//! Off until the engine says who that is when there is none (CR 508.5).
//!
//! `0ad48edf` adds a combat phase after "this main phase". The card data drops the word "main", so the phase is also
//! added when it resolves in another phase, as in an upkeep (CR 500.8). Off until the card data keeps the word.
//!
//! `7ead01b9` and `cc18e782` may be cast converted. The offer is not made for a card that may be cast from
//! another zone by its type (CR 702.162a). Off until it is asked in every zone the card may be cast from.
//!
//! `fcd54631` destroys every creature that was not chosen. The set is read as the creatures that could have been
//! chosen and were not, so one of greater power than the choice allows stays (CR 608.2c). Off until the set beside
//! a choice is every other creature.

/// The refusal of a card whose data says something else than the card.
const DATA: &str = "card data:the release says something else than the card (#7716)";

/// The refusal of a card with a mode whose target word stops at fewer targets than are legal.
const MODE_WORD: &str = "shape:any number of targets in a triggered mode";

/// The refusal of a card whose text runs in the middle of a payment.
const ASKED_IN_A_PAYMENT: &str =
    "engine:automatic payment answers another player's question (CR 608.2d, 616.1)";

/// The refusal of a card by which a player loses the game there, too.
const LOST_IN_A_PAYMENT: &str = "engine:automatic payment answers another player's question, \
     and a loss while an attack cost is paid (CR 608.2d, 508.1i)";

/// The refusal of a card that sets a card type and, by the data, only adds the subtype beside it.
const SUBTYPE_ADDED: &str =
    "card data:a subtype beside a set card type is added, not set (CR 205.1a)";

/// The refusal of a card whose copy exception sets a card type that the card data omits.
const CARD_TYPE_NOT_SET: &str =
    "card data:a copy exception card type is omitted, leaving other card types (CR 205.1a, 707.9b)";

/// The refusal of a card that names the defending player of a creature that may not be attacking.
const NOT_ATTACKING: &str =
    "engine:the defending player of a creature that isn't attacking (CR 508.5)";

/// The refusal of a card that adds a phase after a main phase, by the data after any phase.
const ANY_PHASE: &str =
    "card data:a phase added after this main phase is added after any (CR 500.8)";

/// The refusal of a card that clashes with a player it names.
const GONE_CLASHES: &str =
    "engine:a clash with a player who has left the game is with every player (CR 701.30b)";

/// The refusal of a card whose payer, by the data, has the damage dealt to the controller of the ability.
const DAMAGE_TO_PAYER: &str =
    "card data:a payer's damage is dealt to the ability's controller (CR 118.12)";

/// The refusal of a card whose act is counters that a rule may forbid.
const COUNTERS_BANNED: &str = "compile:an act of counters that a rule forbids (CR 118.12)";

/// The refusal of a card that reveals the library a token of it was shuffled into.
const TOKEN_GONE: &str = "engine:a reveal of the library a token went into (CR 111.7)";

/// The refusal of a card that offers to put an Aura that nothing can hold.
const AURA_UNHELD: &str = "compile:an Aura offered that nothing can hold (CR 608.2d)";

/// The refusal of a creature that its own text moves in place of a loss: where it would die at the same time, a
/// player chooses which move it makes (its ruling of 2017-02-09), and the text is followed after all of the check.
const MOVED_TWICE: &str =
    "engine:an object moved in place of a loss that would die with it (CR 704.3, 614.6)";

/// The refusal of a card that gives escape to spells which may take cards of the graveyard for another cost.
const GIVEN_ESCAPE: &str = "engine:granted escape beside other costs of the graveyard";

/// The refusal of a card that asks for its own mana, which two of its name can have in one pool.
const OWN_MANA: &str = "engine:mana of two objects of one name in one pool (CR 106.3)";

/// The refusal of a card that, with another of it, replaces damage without end.
const TEXTS_LOOP: &str = "engine:a loop of texts inside one replaced event (CR 104.4b, 733.4)";

/// The refusal of a card whose text loses its source to another of its texts.
const TEXT_IN_TEXT: &str = "engine:a text of a source that left inside another of it (CR 608.2h)";

/// The refusal of a card whose X counts a card that its mana needs.
const X_NEEDS_MANA: &str = "engine:an X of cards counts one that the mana needs (CR 107.3a)";

/// The refusal of a card whose published note passes over a player with nothing legal to target.
const PASSED_OVER: &str = "rules:a target for each opponent where one has none (CR 601.2c, 603.3d)";

/// The refusal of a card that may be cast converted from a hand only.
const CONVERTED_FROM_HAND: &str = "engine:a card cast converted from another zone (CR 702.162a)";

/// The refusal of a card that destroys all but the chosen, where not every one could be chosen.
const NOT_CHOOSABLE: &str = "shape:the rest beside a choice with a narrower question (CR 608.2c)";

/// Each card held off and its refusal.
const HELD: &[(&str, &str)] = &[
    (
        "8ca4ca66-30b1-4074-a2e3-545b7682381b",
        "rules:choose both with one legal mode: the rules do not say (CR 603.3c, 603.3d)",
    ),
    ("3c0fe71c-bee1-41d3-aeb5-1723028eedde", DATA),
    ("faffc9fb-32b3-4015-8c3f-e6b45002c050", MODE_WORD),
    ("b187aeeb-5cf5-4b73-a3ef-f39188d2ba33", LOST_IN_A_PAYMENT),
    ("3246eff5-8739-469f-a401-e5de927dd6bb", ASKED_IN_A_PAYMENT),
    ("e7c5a568-3855-4a20-9edf-01a8a6a4ba97", SUBTYPE_ADDED),
    (
        "0727ce6a-aae2-4ddc-9e6c-b18011c5bd37",
        "rules:damage to one player named twice: the rules do not say (CR 120.3a, 608.2c)",
    ),
    ("317ab0b3-1163-4893-a881-4c397feb213d", GONE_CLASHES),
    ("74f4743b-06a9-48e3-9fdf-27a56660ac8e", DAMAGE_TO_PAYER),
    ("ec5dc165-c760-4060-99fb-ec50f87374cb", COUNTERS_BANNED),
    ("fd26127d-6807-41e3-9dcf-20ef257d71d3", TOKEN_GONE),
    ("7d309b18-8dc5-41ee-888c-e275761029e7", AURA_UNHELD),
    ("472efb69-47c8-4c93-b60a-f6dba4364b8c", MOVED_TWICE),
    ("27e0948b-9916-473b-8d8c-a51bdfbc7457", GIVEN_ESCAPE),
    ("6316158c-2f66-4dc4-b78c-c6ff7c39bb77", GIVEN_ESCAPE),
    ("fd06d110-417c-42f5-a7b2-fd032f631dd2", GIVEN_ESCAPE),
    ("32af5f7b-a970-484a-9aff-226749551d32", OWN_MANA),
    ("1f57a9f1-6b95-4395-bdf0-c5289b786ab1", OWN_MANA),
    ("af1553eb-4f9f-4335-9078-56649bd8d8fc", OWN_MANA),
    ("01f29158-2dc9-4b9d-b726-add5d3fd5782", TEXTS_LOOP),
    ("c3ef4311-c7f1-45ae-8bd5-9c05bdf2ae88", TEXT_IN_TEXT),
    ("fe4a9464-1581-40a3-a50f-fc4df8f91444", TEXT_IN_TEXT),
    ("9ffb5615-124e-4848-9e0d-120851bd50e5", X_NEEDS_MANA),
    ("52b88034-bf0f-4d29-b776-40ce421f1107", PASSED_OVER),
    ("dcd97730-b793-4c0c-b158-625ac3656b4a", CARD_TYPE_NOT_SET),
    ("b5585eb5-4df3-4ae2-8c39-a8e7a9706dc2", NOT_ATTACKING),
    ("0ad48edf-49e2-4f3a-b50e-11231a616752", ANY_PHASE),
    ("7ead01b9-def3-4f9d-a860-af64e94cb45e", CONVERTED_FROM_HAND),
    ("cc18e782-a965-404f-96f1-348f3ed799fd", CONVERTED_FROM_HAND),
    ("fcd54631-ea47-49a7-ad5f-9a9a51a815ba", NOT_CHOOSABLE),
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
