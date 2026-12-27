//! Undo, fork, save and load as a trigger whose intervening "if" its row runs from the routine
//! occurs and resolves (CR 603.4): the row writes nothing, so each finds the same trigger.

use super::each_action_undone_and_forked;

/// It triggers, and the answer to it makes its "if" false as it resolves.
#[test]
fn a_trigger_whose_if_its_row_runs_is_undone_forked_and_saved() {
    each_action_undone_and_forked("603/a-real-attacker-asks-who-controls-the-greatest-power");
}

/// It is so both times.
#[test]
fn a_trigger_whose_if_holds_is_undone_forked_and_saved() {
    each_action_undone_and_forked(
        "603/a-real-trigger-takes-a-creature-while-you-control-all-of-the-greatest-power",
    );
}
