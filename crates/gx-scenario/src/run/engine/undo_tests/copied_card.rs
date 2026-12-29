//! Undo, fork, save and load over the copies of a card: made, offered, cast and gone (CR 707.12, 707.12a, 704.5e).
//! The games are the scenario files'.

use super::each_action_undone_and_forked;

#[test]
fn copies_of_a_card_with_the_choice_open_are_undone_saved_and_loaded() {
    for name in [
        "707/a-real-copy-of-a-creature-card-is-cast-and-becomes-a-token",
        "707/a-real-copy-that-is-cast-for-its-cost-has-the-x-its-player-pays",
        "707/a-real-copy-that-is-not-cast-ceases-to-exist",
        "707/a-real-sorcery-copies-an-exiled-card-three-times-and-each-copy-is-cast-or-not",
        "707/a-real-copy-that-waits-in-exile-is-no-target-exiled-card",
        "707/real-copies-that-wait-in-exile-are-not-counted-as-cards",
        "707/a-real-double-faced-copys-token-waits-for-the-answer-to-another-aura",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// The prepared bit, the copy of the spell in exile and its link come and go with the entry (CR 614.12, 723.3a).
#[test]
fn a_copy_that_enters_prepared_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "723/a-real-creature-that-enters-as-a-copy-of-a-prepare-card-enters-prepared",
    );
}
