//! Undo, fork, save and load over a discard that a replacement sends elsewhere (CR 614.6, 701.9a,
//! 701.9c): what a "discards a creature card" ability waits on is the same in the game undone, played
//! on, and loaded. The games are the scenario files'.

use super::*;

#[test]
fn a_discard_put_onto_the_battlefield_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "614/a-real-discarded-creature-put-onto-the-battlefield-is-a-discarded-creature-card",
    );
}

#[test]
fn a_discard_revealed_and_shuffled_away_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "701/a-discarded-creature-revealed-and-shuffled-away-is-still-a-creature-card",
    );
}

/// A card is drawn, and discarded for a later draw of the same batch, whose rows are still held (CR 121.6b, 402.3).
#[test]
fn a_card_drawn_and_discarded_by_one_batch_of_draws_is_undone_saved_and_loaded() {
    each_action_undone_and_forked("121/a-real-card-drawn-and-then-discarded-by-one-replaced-draw");
}
