//! Undo, fork, save and load at each step of a cast whose price a permission changes, the steps in
//! which it is paid among them (`gx-core::control::cast::price`; CR 601.2h, 609.4b, 701.65a), and of the
//! faces a rule of the turn lets be cast from a graveyard (601.3e, 709.3). The
//! games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn a_face_cast_at_another_price_is_undone_saved_and_loaded_while_it_is_paid() {
    for name in [
        "601/a-real-adventure-is-cast-from-exile-with-mana-of-any-type",
        "601/a-real-airbent-card-is-cast-as-its-other-face-for-two",
        "601/a-real-half-is-cast-from-exile-with-mana-of-any-colour",
        "601/a-real-half-is-cast-from-exile-with-mana-of-any-type",
        "601/a-real-sorcery-lets-every-face-be-cast-from-the-graveyard-this-turn",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// What was paid, and that a card was foretold, are read after the cast and stay with the spell and
/// the permanent (CR 702.143c, 702.190a, 702.33d): taken back, forked, saved and loaded alike.
#[test]
fn how_a_spell_was_cast_is_undone_forked_and_saved() {
    for name in [
        "702/a-real-instant-looks-at-two-cards-only-if-it-was-foretold",
        "702/a-real-sneak-cost-counts-as-paid-only-in-the-turn-it-was-paid",
        "702/a-real-creature-kicked-once-deals-damage-once-and-kicked-twice-two-times",
    ] {
        each_action_undone_and_forked(name);
    }
}

#[test]
fn a_permission_for_the_next_spell_is_undone_saved_and_loaded_as_it_is_used_up() {
    for name in [
        "601/a-real-next-sorcery-is-cast-in-another-players-turn-and-the-one-after-it-is-not",
        "607/a-real-two-next-spell-permissions-of-two-chosen-types-keep-their-own-type",
        "607/a-real-next-spell-permission-outlives-the-permanent-that-chose-the-type",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// An added cost: the card shown, a card discarded at random and a counter put on a creature; and what was
/// controlled as the spell became cast, which a copy and the permanent have or lack (CR 601.2h, 601.2i, 707.10).
#[test]
fn an_added_cost_and_what_was_so_as_the_spell_was_cast_are_undone_and_forked() {
    for name in [
        "608/a-real-spell-may-show-a-card-of-a-kind-for-more",
        "608/a-real-counterspell-remembers-the-dragon-controlled-as-it-was-cast",
        "603/a-real-copy-of-a-creature-spell-draws-for-the-card-shown-alone",
        "701/a-real-spell-discards-a-card-at-random-as-it-is-cast",
        "118/a-real-creature-sacrificed-for-the-mana-takes-no-counter",
    ] {
        each_action_undone_and_forked(name);
    }
}
