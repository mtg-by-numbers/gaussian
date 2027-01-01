//! Undo, fork, save and load while phase 1 waits at the first row of a later player for that player's early
//! choices (CR 101.4, 614.12a; `gx-core::replace::phase1`).

use super::each_action_undone_and_forked;

#[test]
fn an_early_choice_after_the_orders_of_other_players_is_undone_saved_and_loaded() {
    for name in [
        "101/a-player-orders-effects-before-the-devour-of-a-later-player",
        "101/a-devour-of-the-first-player-is-asked-before-any-order",
        "101/three-players-devour-and-order-in-turn-order",
        "101/a-devour-after-two-players-orders-comes-before-the-token-it-stands-behind",
        "101/a-devour-behind-a-token-is-asked-before-the-orders-of-its-player",
        "101/a-later-players-copy-behind-a-token-is-chosen-before-its-other-effects",
        "101/a-plain-choice-of-the-first-player-is-asked-before-the-order-of-a-later-one",
        "101/a-plain-choice-an-order-and-a-copy-are-asked-in-turn-order",
        "101/a-type-chosen-before-a-later-players-order-brings-its-counter",
        "101/a-token-for-the-first-player-is-ordered-before-the-later-player-goes-on",
        "101/a-choice-of-the-first-player-comes-before-the-order-for-a-later-players-token",
        "101/a-players-choices-for-a-token-come-before-the-order-of-the-next-player",
        "101/devours-after-hundreds-of-creatures-are-asked-in-turn-order",
        "614/a-creature-a-later-player-devours-still-taps-an-earlier-one",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// The same while the counters of a chosen type wait for the order of what changes them (CR 616.1).
#[test]
fn an_order_for_the_counters_of_a_chosen_type_is_undone_saved_and_loaded() {
    for name in [
        "616/the-counter-of-a-chosen-type-is-ordered-by-two-effects-as-any-other",
        "616/an-effect-for-the-named-type-is-ordered-with-one-that-doubles-counters",
        "614/a-type-named-as-it-enters-meets-an-effect-on-the-counters-of-that-type",
        "616/a-returned-creatures-type-counter-is-ordered-by-two-effects",
        "616/a-type-counter-is-ordered-before-the-counters-of-a-later-player",
        "616/the-counters-of-two-creatures-and-of-a-chosen-type-are-ordered-one-by-one",
        "616/three-orders-around-a-chosen-type-are-asked-in-turn-order",
    ] {
        each_action_undone_and_forked(name);
    }
}
