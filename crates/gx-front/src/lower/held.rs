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
//! `b187aeeb` has the controller of a source draw cards in place of its damage. A mana ability can deal that
//! damage while a cost is paid (CR 605.3b, 615.5), and what stands in place of such a draw may need a routine
//! or an answer, which nothing can give there: the game stops. Off until a draw in a payment can be replaced.
//!
//! `e7c5a568` returns a creature as an artifact of one subtype. The card data sets the card type and adds the
//! subtype, so an artifact creature keeps its own artifact types (CR 205.1a: the new one replaces them). Off
//! until a subtype beside a set card type is set too.
//!
//! `705a1985` and `0887dc95` have an ability that counts its own activations. An object keeps such a count for
//! four of its abilities in a turn; the fifth, on a creature that was given five of them, would stop the game
//! (CR 602.2, 113.2c). Off until the count belongs to the ability and not to a place on the object.
//!
//! `0727ce6a` deals its damage to its controller and to a target, which may be that player too. The card data
//! names the two as one union, whose members are each dealt the damage once. The rules do not say whether a
//! player named twice is dealt it once or twice (CR 120.3a, 608.2c). Off until that is known.
//!
//! `db616096` may return itself attached to a creature that shares a type with the one that died. Its player is
//! asked also when the card has left the graveyard and when no such creature is there, so when it can't be done
//! (CR 608.2d). Off until both are tested before the question (#7905).

/// The refusal of a card whose data says something else than the card.
const DATA: &str = "card data:the release says something else than the card (#7716)";

/// The refusal of a card with a mode whose target word stops at fewer targets than are legal.
const MODE_WORD: &str = "shape:any number of targets in a triggered mode";

/// The refusal of a card whose damage becomes draws, also while a cost is paid.
const DRAWS_IN_A_PAYMENT: &str =
    "engine:damage replaced by draws while a cost is paid (CR 605.3b, 615.5)";

/// The refusal of a card that sets a card type and, by the data, only adds the subtype beside it.
const SUBTYPE_ADDED: &str =
    "card data:a subtype beside a set card type is added, not set (CR 205.1a)";

/// The refusal of a card that counts the activations of its own ability.
const COUNTED_ABILITY: &str =
    "engine:a fifth ability of one object that counts its activations (CR 602.2, 113.2c)";

/// Each card held off and its refusal.
const HELD: &[(&str, &str)] = &[
    (
        "8ca4ca66-30b1-4074-a2e3-545b7682381b",
        "rules:choose both with one legal mode: the rules do not say (CR 603.3c, 603.3d)",
    ),
    ("3c0fe71c-bee1-41d3-aeb5-1723028eedde", DATA),
    ("faffc9fb-32b3-4015-8c3f-e6b45002c050", MODE_WORD),
    ("b187aeeb-5cf5-4b73-a3ef-f39188d2ba33", DRAWS_IN_A_PAYMENT),
    ("e7c5a568-3855-4a20-9edf-01a8a6a4ba97", SUBTYPE_ADDED),
    ("705a1985-ed39-4a4b-812e-a677170b596e", COUNTED_ABILITY),
    ("0887dc95-3e75-4f72-bf05-4067d3785376", COUNTED_ABILITY),
    (
        "0727ce6a-aae2-4ddc-9e6c-b18011c5bd37",
        "rules:damage to one player named twice: the rules do not say (CR 120.3a, 608.2c)",
    ),
    (
        "db616096-ce15-4c32-b8ff-0fda4dd3b0de",
        "compile:a step asked about though its Aura or every host is gone (CR 608.2d)",
    ),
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
