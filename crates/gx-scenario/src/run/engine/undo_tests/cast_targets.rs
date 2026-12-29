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

/// A permission to cast a card from another zone leaves it an alternative cost of its own (CR 118.9): a sneak cost paid
/// from a graveyard, and an evoke cost from the top of a library.
#[test]
fn a_cards_own_cost_paid_by_permission_is_undone_forked_and_saved() {
    each_action_undone_and_forked(
        "702/a-real-sneak-card-is-cast-from-the-graveyard-in-the-declare-blockers-step",
    );
    each_action_undone_and_forked(
        "702/a-real-evoke-card-is-cast-from-the-top-of-the-library-for-its-evoke-cost-alone",
    );
}

/// The cost that a target adds or takes off is asked for with the card on the stack (CR 601.2a, 601.2f), and that
/// look leaves nothing behind.
#[test]
fn a_cost_by_a_target_that_changes_with_the_cast_is_undone_forked_and_saved() {
    each_action_undone_and_forked(
        "601/a-real-spell-in-a-graveyard-is-offered-at-the-lower-cost-of-a-target-that-loses-shroud-as-it-is-cast",
    );
    each_action_undone_and_forked(
        "601/a-real-spell-in-a-graveyard-is-not-offered-when-only-the-target-with-an-added-cost-is-left-as-it-is-cast",
    );
    each_action_undone_and_forked(
        "601/a-real-spell-that-costs-less-for-a-white-target-is-offered-for-one-that-its-cast-makes-legal",
    );
}
