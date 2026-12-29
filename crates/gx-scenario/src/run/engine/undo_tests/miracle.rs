//! Undo, fork, save and load over the question of a drawn miracle card, its trigger and its cast (CR
//! 702.94a), alone and between the draws of one spell (CR 121.2). The games are the scenario files'.

use super::*;

#[test]
fn a_drawn_miracle_card_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "702/a-real-miracle-card-drawn-in-the-draw-step-is-cast-from-its-trigger",
    );
}

#[test]
fn a_miracle_question_between_two_draws_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "702/a-real-miracle-question-stands-between-the-two-draws-of-one-spell",
    );
}

#[test]
fn the_draws_waiting_under_a_miracle_question_are_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "702/a-real-miracle-question-stands-between-the-two-draws-a-replacement-made",
    );
}

#[test]
fn the_questions_of_two_permanents_and_a_miracle_about_one_card_are_undone_saved_and_loaded() {
    each_action_undone_and_forked("607/two-real-judges-and-a-miracle-each-ask-once-about-one-card");
}

#[test]
fn the_question_of_a_permanent_between_two_draws_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "607/a-real-judge-asks-between-the-two-draws-that-one-was-replaced-by",
    );
}
