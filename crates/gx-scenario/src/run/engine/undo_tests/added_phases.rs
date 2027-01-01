//! Undo, fork, save and load while combat and main phases are added again and again (CR 500.8): an entry
//! of the turn's plan carries how often it waits, one use is split off as it begins, and what is over is
//! taken out. The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn equal_added_phases_are_undone_saved_and_loaded() {
    for name in [
        "500/a-real-ability-activated-nine-times-in-one-combat-adds-nine-combats",
        "500/a-real-ability-activated-in-each-of-ten-combats-adds-the-next",
        "500/a-real-enchantment-activated-twenty-times-in-a-turn-adds-twenty-pairs-of-phases",
        "500/a-real-combat-added-twice-in-an-added-main-phase-comes-twice",
        "500/a-real-main-phase-with-two-combats-added-is-followed-by-both-and-by-the-turns-own",
        "500/a-real-turn-of-seven-added-combats-in-four-phases-has-room",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// The turn's count of main phases (CR 505.1b) is undone, saved and loaded with the turn.
#[test]
fn the_count_of_main_phases_is_undone_saved_and_loaded() {
    for name in [
        "505/a-real-second-main-phase-is-the-second-though-the-combat-phase-is-skipped",
        "505/a-real-added-main-phase-is-the-second-and-the-printed-one-the-third",
        "505/a-real-main-phase-added-after-the-second-is-the-third",
        "505/a-real-second-main-phase-trigger-comes-once-in-a-turn-of-four-main-phases",
    ] {
        each_action_undone_and_forked(name);
    }
}
