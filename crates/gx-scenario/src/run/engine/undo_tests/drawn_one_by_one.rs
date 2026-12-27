//! Undo, fork, save and load over the draws that take the place of one draw (CR 121.2) and over a
//! declined replacement of a draw whose card the text after it reads (CR 121.6c). The games are the
//! scenario files'.

use super::*;

#[test]
fn a_question_about_the_second_of_two_draws_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "121/a-real-doubled-draw-is-made-before-dredge-is-asked-for-the-second",
    );
}

#[test]
fn a_second_draw_that_waits_under_a_miracle_question_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "702/a-real-miracle-question-stands-before-dredge-for-the-second-of-two-draws",
    );
}

#[test]
fn a_declined_dredge_keeps_the_drawn_card_when_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "121/a-real-draw-whose-dredge-is-declined-still-discards-the-card-it-drew",
    );
}
