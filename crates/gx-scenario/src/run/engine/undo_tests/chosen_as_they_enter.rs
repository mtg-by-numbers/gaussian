//! Undo, fork, save and load over permanents that enter with counters counted by what is chosen for them, with a
//! number less X, or with the static ability of a chosen word (CR 607.2d, 107.1b, 607.2f). The games are the
//! scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn chosen_as_they_enter_undone_saved_and_loaded() {
    for name in [
        "607/a-real-plaque-has-a-counter-for-each-creature-of-the-type-chosen-for-it",
        "607/a-real-tree-dies-of-the-counters-that-the-choice-brings",
        "616/a-doubler-of-counters-doubles-those-counted-by-the-real-choice",
        "611/a-real-siege-lets-lands-be-played-from-the-graveyard-by-its-second-word-alone",
        "107/a-real-beast-cast-with-two-enters-tapped-with-the-one-counter-that-is-left",
    ] {
        each_action_undone_and_forked(name);
    }
}
