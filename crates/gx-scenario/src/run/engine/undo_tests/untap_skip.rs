//! Undo, fork, save and load with permanents that don't untap during a player's next untap step (CR
//! 502.3, 611.2a): the row outlives the spell that wrote it, whose place another object may take, and
//! ends with that step. The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn an_untap_step_that_leaves_permanents_tapped_is_undone_saved_and_loaded() {
    for name in [
        "502/a-real-player-s-lands-stay-tapped-through-one-untap-step",
        "502/a-real-untap-ban-on-a-player-who-left-holds-for-nobody",
        "502/a-real-two-untap-bans-on-one-player-end-with-the-same-step",
        "502/a-real-untap-ban-waits-through-a-skipped-untap-step",
    ] {
        each_action_undone_and_forked(name);
    }
}
