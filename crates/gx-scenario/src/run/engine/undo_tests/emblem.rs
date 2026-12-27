//! Undo, fork, save and load with a player's emblem (CR 114.4): the creature type chosen as it was
//! made (CR 607.2d) and its activated ability (CR 602.2). The games are the scenario files'.

use super::*;

#[test]
fn an_emblem_with_a_chosen_type_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "607/a-real-emblem-keeps-the-creature-type-chosen-as-it-was-made",
    );
}

#[test]
fn an_emblem_s_activated_ability_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "109/a-real-emblem-s-activated-ability-is-its-owner-s-from-the-command-zone",
    );
}
