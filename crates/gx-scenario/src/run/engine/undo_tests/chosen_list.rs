//! Undo and fork where one value of a short list is chosen as something resolves (CR 608.2d): by its
//! controller, by the player it targets, by each player in turn, and a creature type but one.

use super::each_action_undone_and_forked;

#[test]
fn a_value_chosen_from_a_short_list_is_undone_and_forked() {
    for name in [
        "205/a-real-creature-type-choice-other-than-one-type-does-not-offer-it",
        "305/a-real-land-becomes-the-basic-land-type-chosen-until-end-of-turn",
        "201/a-real-ability-has-its-target-player-choose-the-name-of-the-card-they-reveal",
        "701/a-real-dig-takes-the-first-card-of-the-kind-chosen-and-puts-the-rest-at-the-bottom",
        "603/a-real-delayed-trigger-gives-landwalk-of-the-land-type-chosen-as-it-resolves",
        "702/a-real-enchantment-has-each-player-choose-a-kind-that-phases-out-in-their-upkeep",
        "800/a-real-choice-of-a-target-s-controller-who-leaves-passes-to-another-player",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// A question in a loop over the players names where the earlier picks are kept (CR 101.4b): taken back, forked,
/// saved and loaded with picks that are named and with picks that stay face down.
#[test]
fn earlier_picks_of_a_loop_are_undone_forked_and_saved() {
    each_action_undone_and_forked("101/everything-each-player-chose-is-destroyed-at-one-time");
    each_action_undone_and_forked(
        "101/a-real-optional-discard-shows-the-cards-chosen-before-face-down",
    );
    each_action_undone_and_forked("101/a-real-counted-sacrifice-shows-the-creatures-chosen-before");
    each_action_undone_and_forked(
        "101/a-real-loss-avoided-in-two-ways-shows-the-picks-of-either-kind-to-the-players-after",
    );
    each_action_undone_and_forked(
        "101/a-real-vote-for-a-permanent-tells-each-voter-how-many-votes-there-are",
    );
    each_action_undone_and_forked(
        "101/a-real-vote-for-a-word-tells-each-voter-how-many-votes-there-are",
    );
}

/// "Any player may give up so many": the yes, each pick, and the one move of what all of them picked (CR 101.4,
/// 118.12); and what the ability's controller does once an opponent has let them.
#[test]
fn an_offer_to_every_player_is_undone_forked_and_saved() {
    for name in [
        "101/a-real-offer-of-two-creatures-is-asked-of-each-who-has-two",
        "101/a-real-spell-is-countered-once-a-player-discards-three",
        "118/a-real-attacker-deals-no-damage-once-a-player-exiles-three-cards",
        "118/a-real-search-gives-the-card-or-draws-three",
        "118/a-real-kraken-is-tapped-by-an-opponents-tapped-creature",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// Several cards picked and put on the bottom of a library in an order their owner says (CR 118.12a, 401.4).
#[test]
fn cards_put_on_the_bottom_to_keep_a_permanent_are_undone_and_forked() {
    each_action_undone_and_forked(
        "118/a-real-beast-stays-for-two-cards-put-on-the-bottom-of-the-library",
    );
}
