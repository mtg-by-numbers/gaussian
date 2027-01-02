//! Undo, fork, save and load with permanents that let their player play cards from exile (CR 601.1a,
//! 607.2a, 611.3a). The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn a_play_by_a_permission_over_exile_is_undone_saved_and_loaded() {
    for name in [
        "607/a-real-specters-permission-is-over-the-cards-it-exiled-and-ends-as-it-leaves",
        "601/a-real-permission-to-cast-exiled-spells-plays-no-land-and-holds-in-any-turn",
        "601/a-real-rogue-casts-the-exiled-card-of-another-player-as-though-it-had-flash",
        "611/a-real-hoarder-plays-cards-of-others-with-its-counters-whoever-put-them-there",
        "611/a-real-frog-plays-the-cards-its-player-owns-with-a-croak-counter",
        "611/a-real-thief-casts-the-exiled-card-only-while-seven-cards-are-in-the-graveyard",
        "611/a-real-enchantment-plays-each-face-of-the-card-it-exiled-once-its-player-attacked",
        "611/a-real-enchantment-lets-its-player-play-the-exiled-land-once-an-opponent-lost-life",
    ] {
        each_action_undone_and_forked(name);
    }
}
