//! Undo, fork, save and load while an ability about the targets of a spell as it was cast waits on
//! the stack, once for each of its group (CR 603.2, 608.2c).

use super::each_action_undone_and_forked;

/// Two creatures, one of them a target twice: the ability waits as the cast and the passes are
/// taken back, saved and loaded.
#[test]
fn an_ability_about_a_spells_targets_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "603/a-real-caster-gives-flying-to-each-creature-its-spell-targets",
    );
}

/// The spell has another target by the time the ability resolves: the one it was cast at is kept.
#[test]
fn the_targets_a_spell_was_cast_with_are_saved_and_loaded() {
    each_action_undone_and_forked(
        "115/a-real-spell-with-a-new-target-keeps-the-creature-it-was-cast-at",
    );
}

/// A listing puts the card on the stack under an undo mark to ask for its targets (CR 601.2a, 601.2c): the game is as
/// it was after, for a card in a hand, a graveyard and exile.
#[test]
fn a_look_at_targets_from_the_stack_leaves_no_trace() {
    each_action_undone_and_forked(
        "601/a-real-spell-in-hand-is-offered-for-a-target-that-grows-as-it-is-cast",
    );
    each_action_undone_and_forked(
        "601/a-real-spell-in-a-graveyard-is-offered-for-a-target-that-shrinks-as-it-is-cast",
    );
    each_action_undone_and_forked(
        "601/a-real-spell-in-exile-is-offered-for-a-target-that-shrinks-as-it-is-cast",
    );
}
