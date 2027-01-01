//! Undo, save and load where a mode is drawn at random as an ability is put on the stack, where an object remembers
//! the modes chosen for it, and between the modes and the players of an ability with a player for each mode
//! (CR 603.3c, 700.2), and of what a spell keeps of the moment it was cast (CR 601.2i).

use super::each_action_undone_and_forked;

#[test]
fn a_mode_drawn_at_random_is_undone_and_forked() {
    each_action_undone_and_forked("700/a-real-copy-of-a-random-mode-keeps-the-mode");
}

#[test]
fn a_mode_that_was_chosen_is_undone_and_forked() {
    each_action_undone_and_forked(
        "700/a-real-ability-offers-a-mode-once-each-turn-for-each-source",
    );
}

#[test]
fn modes_with_a_player_each_are_undone_and_forked() {
    for name in [
        "700/a-real-pair-of-modes-each-with-a-player-of-its-own",
        "700/a-real-dying-creature-gives-each-of-three-opponents-a-mode",
        "700/a-real-copy-of-modes-with-a-player-each-keeps-them-apart",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// "Choose up to X" and a mode that chance or the player names by a condition (CR 603.3c, 700.2b).
#[test]
fn modes_counted_or_named_by_a_condition_are_undone_and_forked() {
    for name in [
        "700/a-real-entry-chooses-up-to-x-of-four-modes",
        "603/a-real-entry-that-chooses-no-mode-of-up-to-x-is-removed",
        "700/a-real-attack-names-its-mode-only-after-a-discard",
        "700/a-real-attack-after-a-discard-lets-its-controller-choose-the-mode",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// A target nobody chooses: chance names it as the ability is put on the stack or activated (CR 603.3d, 602.2b).
#[test]
fn a_target_drawn_at_random_is_undone_and_forked() {
    for name in [
        "603/a-real-entry-fights-a-creature-named-at-random",
        "115/a-real-ability-deals-damage-to-any-target-named-at-random",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// CR 601.2i, 707.10: the answer is written as the spell becomes cast, and a copy, not being cast, has no other than no.
#[test]
fn what_was_controlled_as_a_spell_was_cast_is_undone_and_forked() {
    for name in [
        "608/a-real-spell-keeps-what-was-controlled-as-it-was-cast",
        "608/a-real-spell-cast-with-the-mana-of-what-it-asks-for-finds-it-gone",
        "707/a-real-copy-of-a-spell-was-not-cast-so-nothing-was-controlled-as-it-was",
        "707/a-real-copy-of-a-countered-spell-was-not-cast-either",
        "707/a-real-copy-of-a-card-is-cast-with-a-faerie",
    ] {
        each_action_undone_and_forked(name);
    }
}
