//! Undo, fork, save and load with a ban on casting that an effect gives a player for a time (CR
//! 101.2, 601.3, 611.2a): before it stands, while it stands and after it ends, the listing says the
//! same in the game that was loaded. The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn a_ban_an_effect_gives_is_undone_saved_and_loaded() {
    for name in [
        "601/a-real-attack-bars-the-defending-player-alone",
        "601/a-real-effect-bars-a-target-player-from-creature-spells-for-the-turn",
        "601/a-real-effect-bars-every-player-its-own-controller-too",
        "601/a-real-effect-bars-the-opponents-of-the-player-who-paid-for-it",
        "601/a-real-tax-of-an-effect-ends-as-its-controllers-turn-begins",
    ] {
        each_action_undone_and_forked(name);
    }
}
