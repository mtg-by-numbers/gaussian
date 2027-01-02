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

/// The yes or no about another player's card, its exile and what follows from it are a turn's
/// answers like any other: taken back, forked, saved and loaded (CR 400.7e, 608.2c).
#[test]
fn an_exile_from_another_players_graveyard_is_undone_and_forked() {
    each_action_undone_and_forked(
        "406/a-creature-owned-by-another-is-exiled-by-the-player-who-controlled-it",
    );
    each_action_undone_and_forked(
        "400/a-creature-owned-by-another-kept-in-its-graveyard-gives-nothing",
    );
}

/// The counters of a creature that died, or phased out, while the trigger about it waited are read from the group it
/// is a member of (CR 608.2h).
#[test]
fn a_counter_read_of_a_creature_that_is_gone_is_undone_and_forked() {
    each_action_undone_and_forked(
        "608/a-real-creature-that-died-is-known-with-the-counter-it-had-when-it-dealt-damage",
    );
    each_action_undone_and_forked(
        "608/a-real-creature-that-phased-out-is-known-with-the-counter-it-had-when-it-dealt-damage",
    );
}
