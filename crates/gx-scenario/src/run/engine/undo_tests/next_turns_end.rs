//! Undo, fork, save and load over the end of a turn that ends what lasts "until the end of your next turn"
//! (CR 611.2a, 514.2, 800.4m), and of an emblem another player got (CR 114.2). The games are the scenario
//! files'.

use super::each_action_undone_and_forked;

#[test]
fn what_lasts_until_the_end_of_your_next_turn_is_undone_saved_and_loaded() {
    for name in [
        "611/a-real-theft-until-the-end-of-your-next-turn-lasts-through-that-turn",
        "611/a-real-theft-until-the-end-of-your-next-turn-ends-with-an-extra-turn",
        "611/a-real-order-to-attack-a-player-lasts-until-the-end-of-your-next-turn",
        "800/a-real-order-until-the-end-of-a-leavers-next-turn-ends-as-that-turn-would-have-begun",
        "800/a-real-order-until-the-end-of-your-next-turn-ends-with-the-turn-its-player-left-in",
        "611/a-real-theft-until-the-end-of-your-next-turn-lasts-through-a-second-cleanup-step",
    ] {
        each_action_undone_and_forked(name);
    }
}

#[test]
fn another_players_emblem_is_undone_saved_and_loaded() {
    each_action_undone_and_forked("114/a-real-emblem-is-the-targeted-opponents-own");
}
