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
    ] {
        each_action_undone_and_forked(name);
    }
}
