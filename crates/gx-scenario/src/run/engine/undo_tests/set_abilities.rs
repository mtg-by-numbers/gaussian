//! Undo, fork, save and load as a permanent uses an ability it has from a set of cards (CR 113.10):
//! one that looks for cards of a type its own giver never chose (CR 607.5a). The game is the
//! scenario file's.

use super::*;

#[test]
fn an_ability_of_a_set_with_no_chosen_type_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "607/a-real-ability-of-a-set-that-names-a-chosen-type-finds-no-card",
    );
}
