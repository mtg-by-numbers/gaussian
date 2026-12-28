//! A delayed trigger that waits for one turn (CR 603.7a, 603.7b): the turn's tag, in the queue and while the turn
//! runs, and the number its trigger keeps are undone, copied and saved with the game.

use super::each_action_undone_and_forked;

/// An extra turn with a tag waits while a newer one is taken, runs, and is over.
#[test]
fn an_extra_turn_that_a_trigger_waits_for_is_undone_and_forked() {
    each_action_undone_and_forked(
        "500/a-real-extra-turn-is-lost-in-that-turn-and-not-in-a-newer-extra-turn",
    );
}

/// The next turn of a player, with three turns before it.
#[test]
fn a_next_turn_that_a_trigger_waits_for_is_undone_and_forked() {
    each_action_undone_and_forked(
        "603/a-real-token-made-in-its-players-turn-goes-at-their-next-end-step",
    );
}
