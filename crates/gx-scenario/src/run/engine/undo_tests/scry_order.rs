//! `gx-scenario::run::engine::undo_tests::scry_order`: the answers of a scry or a surveil, each undone, and
//! the game saved and loaded between two of them (CR 701.22a, 701.25a).

use super::each_action_undone_and_forked;

/// The order of what is placed so far stands in the library itself.
#[test]
fn every_answer_of_a_long_scry_is_undone_saved_and_loaded() {
    for name in [
        "701/a-scry-of-six-orders-both-ends-out-of-sight",
        "401/a-real-scry-of-two-hides-the-cards-from-who-had-seen-them",
        "401/a-real-surveil-of-two-hides-the-kept-cards-from-who-had-seen-them",
        "701/a-real-scry-of-seven-orders-both-ends-out-of-sight",
        "701/a-real-scry-of-twelve-and-one-of-six-name-every-place",
        "701/a-real-surveil-of-more-than-the-library-holds-takes-all-of-it",
        "701/a-real-scry-ends-with-the-player-who-leaves-in-the-middle-of-it",
    ] {
        each_action_undone_and_forked(name);
    }
}
