//! Undo, fork, save and load as a permanent enters whose own static, or one already there, has a
//! condition (CR 614.12): the copies are saved while the question of the copy is open. The games are
//! the scenario files'.

use super::*;

#[test]
fn a_permanent_that_enters_with_a_condition_of_its_own_is_undone_saved_and_loaded() {
    for board in [
        "614/a-real-artifact-that-is-a-creature-with-three-artifacts-enters-untapped-as-the-second",
        "614/a-real-copy-of-an-artifact-that-is-a-creature-with-three-artifacts-enters-untapped-as-the-second",
        "614/a-real-planeswalker-that-is-a-creature-on-its-turn-enters-untapped-on-another-turn",
        "614/a-real-copy-of-a-planeswalker-that-is-a-creature-on-its-turn-enters-untapped-on-another-turn",
        "614/a-real-vehicle-that-is-a-creature-on-other-turns-enters-untapped-on-its-controllers-turn",
        "614/a-real-copy-of-a-vehicle-that-is-a-creature-on-other-turns-enters-untapped-on-its-controllers-turn",
        "614/a-real-artifact-that-is-a-creature-on-other-turns-gets-no-entry-counter-on-its-controllers-turn",
        "614/a-real-creature-that-is-a-bear-on-its-turn-enters-as-a-human-on-another-turn",
        "614/a-real-creature-that-is-a-dragon-after-two-entries-enters-as-a-human-as-the-first",
        "614/a-real-artifact-that-is-a-creature-with-three-artifacts-enters-untapped-as-the-third",
        "614/a-real-creature-that-is-a-dragon-after-two-entries-enters-as-a-human-as-the-second",
        "614/a-real-god-enters-untapped-with-its-own-symbol-as-the-fifth",
        "614/a-real-shifter-that-leaves-the-graveyard-counts-itself-there",
    ] {
        each_action_undone_and_forked(board);
    }
}

#[test]
fn a_permanent_that_enters_beside_a_static_with_a_condition_is_undone_saved_and_loaded() {
    for board in [
        "614/a-real-artifact-enters-untapped-while-the-permanent-that-makes-it-a-creature-on-its-turn-waits",
        "614/a-real-artifact-enters-tapped-under-the-permanent-that-makes-it-a-creature-on-its-turn",
        "614/a-real-enchantment-enters-untapped-while-a-permanent-that-asks-for-five-has-three",
    ] {
        each_action_undone_and_forked(board);
    }
}
