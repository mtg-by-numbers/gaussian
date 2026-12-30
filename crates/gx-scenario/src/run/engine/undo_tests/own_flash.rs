//! Undo, fork, save and load over a spell cast by its own permission as though it had flash, what it was cast by on the
//! stack, and the trigger that waits for the cleanup step (CR 601.3, 603.7, 514.3a). The games are the scenario files'.

use super::*;

#[test]
fn a_spell_cast_by_its_own_flash_is_undone_saved_and_loaded() {
    for name in [
        "514/a-real-enchantment-cast-by-its-own-flash-is-sacrificed-as-the-cleanup-step-begins",
        "514/a-real-enchantment-cast-by-its-own-flash-in-a-cleanup-step-is-sacrificed-in-the-one-after-it",
        "701/a-real-enchantment-cast-by-its-own-flash-is-sacrificed-by-the-player-who-stole-it",
        "707/a-real-copy-of-an-enchantment-cast-by-its-own-flash-is-not-sacrificed",
        "725/a-real-enchantment-cast-by-its-own-flash-is-sacrificed-though-the-turn-is-ended",
        "514/three-real-tokens-are-exiled-in-the-cleanup-step-and-ones-made-in-it-in-the-next",
        "702/a-real-enchantment-cast-for-a-miracle-in-another-players-turn-is-not-sacrificed",
    ] {
        each_action_undone_and_forked(name);
    }
}
