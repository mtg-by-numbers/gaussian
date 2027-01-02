//! Undo, fork, save and load over a set exiled until its source leaves, which one record holds (CR
//! 610.3, 610.3d; `gx-core::trigger::held`), and over effects with other ends. The games are the scenario files'.

use super::*;

#[test]
fn two_sets_held_until_their_sources_leave_are_undone_saved_and_loaded() {
    each_action_undone_and_forked("610/two-real-exiles-until-each-leaves-return-their-own-sets");
}

#[test]
fn a_set_that_lost_a_card_meanwhile_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "610/a-card-that-left-a-real-exile-meanwhile-does-not-come-back-with-the-rest",
    );
}

/// An effect until the end of a player's next combat phase, made in another player's turn, in that
/// player's own combat phase, and with the creature lent to another player (CR 611.2a, 511.3).
#[test]
fn an_effect_for_a_players_next_combat_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "611/a-real-order-to-attack-is-for-the-next-combat-of-that-player-and-no-other",
    );
    each_action_undone_and_forked(
        "611/a-real-order-to-attack-is-for-the-second-combat-of-the-turn-it-was-made-in",
    );
    each_action_undone_and_forked(
        "611/a-real-order-to-attack-is-for-the-combat-of-the-player-who-has-the-creature-by-then",
    );
    each_action_undone_and_forked(
        "725/a-real-order-to-attack-ends-with-the-combat-in-which-the-turn-is-ended",
    );
}

/// Cascade given to the spells of a turn, and a colour a spell takes to the battlefield (CR 702.85a,
/// 400.7a).
#[test]
fn cascade_of_a_turn_and_a_colour_kept_by_a_spell_are_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "702/a-real-combat-hit-gives-cascade-to-the-spells-cast-from-hand-this-turn",
    );
    each_action_undone_and_forked(
        "400/a-real-ability-whitens-a-spell-and-the-permanent-it-becomes-until-the-turn-ends",
    );
}
