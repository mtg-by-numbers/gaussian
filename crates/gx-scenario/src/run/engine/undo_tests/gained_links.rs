//! Undo, fork, save and load while an ability an object has from another card is on the stack, linked to
//! what another ability of that card exiled or counted (CR 607.5). The games are the scenario files'.

use super::*;

#[test]
fn a_gained_linked_ability_on_the_stack_is_undone_saved_and_loaded() {
    for board in [
        "607/two-real-artifacts-that-give-the-same-pair-each-give-their-own",
        "607/a-real-creature-given-its-own-text-keeps-the-two-pairs-apart",
        "607/a-real-ability-given-by-two-cards-counts-the-resolutions-of-each-apart",
        "607/a-copy-of-a-real-gained-ability-is-linked-to-the-same-card",
        "607/a-real-gained-permission-is-for-no-card-its-source-exiled-itself",
        "607/a-real-gained-pair-that-hides-a-card-opens-its-own-alone",
        "607/a-real-exiler-of-another-card-exiles-though-that-card-has-gone",
        "607/a-real-gained-ability-reads-no-type-that-its-card-or-another-one-chose",
    ] {
        each_action_undone_and_forked(board);
    }
}

#[test]
fn an_exiler_that_becomes_a_copy_is_undone_saved_and_loaded() {
    for board in [
        "607/a-real-exiler-that-became-a-copy-does-not-give-back-what-it-exiled-before",
        "607/a-real-exiler-that-became-a-copy-of-its-own-card-does-not-give-back-what-it-exiled-before",
        "607/a-real-exiler-whose-copy-effect-has-ended-gives-back-what-it-exiled",
        "607/a-real-exiler-that-becomes-a-copy-of-itself-keeps-the-abilities-it-exiled-apart",
        "607/a-real-artifact-that-is-a-copy-of-the-same-card-again-does-not-give-back-what-the-first-copy-exiled",
        "607/a-real-artifact-made-a-copy-of-the-same-card-twice-in-a-turn-has-two-pairs",
    ] {
        each_action_undone_and_forked(board);
    }
}
