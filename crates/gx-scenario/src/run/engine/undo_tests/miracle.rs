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

#[test]
fn a_miracle_that_a_card_was_given_is_undone_saved_and_loaded() {
    for name in [
        "702/a-real-given-miracle-is-cast-for-its-cost-after-its-giver-has-left",
        "702/a-real-given-miracle-is-revealed-though-its-givers-owner-left-the-game-first",
        "702/a-real-card-with-miracle-is-offered-for-its-own-cost-and-for-the-one-it-was-given",
        "702/two-real-givers-of-miracle-at-two-costs-each-ask-and-a-copy-of-one-asks-no-more",
        "702/a-replaced-draw-goes-on-where-the-first-card-was-given-no-miracle",
        "702/a-real-adventurer-given-miracle-is-cast-as-its-adventure",
        "702/a-real-fuse-card-is-cast-fused-for-the-miracle-it-was-given",
        "702/a-real-miracle-given-twice-by-the-same-card-is-cast-once",
        "702/a-real-miracle-is-asked-about-after-the-giver-of-the-one-before-left-the-game",
    ] {
        each_action_undone_and_forked(name);
    }
}
