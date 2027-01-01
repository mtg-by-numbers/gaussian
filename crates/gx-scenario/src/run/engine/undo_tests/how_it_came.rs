//! Undo, fork, save and load while something remembers how objects moved: the cards a surveil put away
//! (CR 701.25a), how a group entered (CR 603.2c), what was attached to a creature that died
//! (CR 603.10a). The games are the scenario files'.

use super::*;

#[test]
fn a_card_a_surveil_put_away_is_undone_saved_and_loaded() {
    each_action_undone_and_forked("608/a-real-surveil-gives-back-the-card-it-put-away");
}

/// The trigger waits on the stack while one of the group leaves.
#[test]
fn a_group_one_of_which_left_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "608/a-real-trigger-remembers-a-creature-that-left-before-it-resolves",
    );
}

/// The count is taken as the creature dies and read when its Auras are gone.
#[test]
fn a_count_of_what_was_attached_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "608/a-real-trigger-draws-for-each-of-your-auras-on-the-creature-that-died",
    );
}

/// What was cast by another and enters under your control is saved with the permanent the spell
/// becomes and taken back with it, forked, saved and loaded alike (CR 601.2a, 603.4).
#[test]
fn a_spell_cast_by_another_entering_under_your_control_is_undone_saved_and_loaded() {
    for board in [
        "601/a-spell-cast-by-another-that-enters-under-your-control-gives-no-counter",
        "601/a-spell-cast-by-another-that-enters-under-your-control-makes-no-copy",
        "611/a-spell-cast-by-another-that-enters-under-your-control-keeps-haste",
        "601/a-spell-cast-by-another-that-enters-under-your-control-returns-a-creature",
        "608/a-spell-cast-by-another-that-enters-under-your-control-returns-a-creature-after-it-dies",
    ] {
        each_action_undone_and_forked(board);
    }
}
