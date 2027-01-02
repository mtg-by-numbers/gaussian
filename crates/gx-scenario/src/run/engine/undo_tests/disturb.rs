//! Undo, fork, save and load of a card cast with disturb: on the stack, as a permanent and as it is
//! exiled in place of a graveyard (CR 702.146a, 702.146b, 614.1a). The games are the scenario files'.

use super::*;

#[test]
fn a_disturb_cast_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "702/a-real-disturb-creature-is-cast-transformed-and-exiled-when-it-dies",
    );
    each_action_undone_and_forked(
        "704/a-real-disturb-aura-attaches-and-is-exiled-with-its-host-gone",
    );
    each_action_undone_and_forked(
        "702/a-real-disturb-spell-is-judged-by-its-back-face-and-exiled-when-countered",
    );
}

#[test]
fn a_transform_that_is_skipped_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "701/a-real-transform-if-you-do-skips-when-second-trigger-cannot-transform",
    );
}

#[test]
fn prowl_and_haunt_are_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "702/a-real-prowl-sorcery-pays-tax-and-reduction-and-copy-copies-prowl",
    );
    each_action_undone_and_forked(
        "702/a-real-haunt-creature-exiles-and-triggers-only-while-in-exile",
    );
    each_action_undone_and_forked("702/a-real-stolen-haunt-creature-owner-controls-exile-trigger");
    each_action_undone_and_forked("702/a-real-stolen-haunt-creature-owner-gets-tokens");
}

#[test]
fn window_conditions_are_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "500/a-real-end-step-blink-adds-one-extra-end-step-only-on-first-end-step",
    );
    each_action_undone_and_forked(
        "500/a-real-extra-turn-sphinx-takes-extra-turn-and-cant-attack-in-extra-turn",
    );
    each_action_undone_and_forked(
        "500/a-real-untap-step-trigger-adds-an-extra-upkeep-after-upkeep",
    );
    each_action_undone_and_forked("513/a-real-opponents-end-step-flash-grants-flash-only-then");
}

#[test]
fn gain_abilities_of_are_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "606/a-real-loyalty-sharing-walker-grants-loyalty-abilities-to-other-walkers",
    );
    each_action_undone_and_forked(
        "613/a-real-opponent-keyword-copier-gains-flying-and-colour-protection-only",
    );
    each_action_undone_and_forked(
        "401/a-real-top-library-goblin-grants-activated-abilities-from-top",
    );
    each_action_undone_and_forked(
        "401/a-real-top-library-artifact-creature-grants-activated-and-mana-abilities",
    );
    each_action_undone_and_forked(
        "613/a-real-opponent-keyword-copier-depends-on-layer6-ability-removal",
    );
    each_action_undone_and_forked("613/a-keyword-dependency-loop-falls-back-to-timestamp-order");
}

#[test]
fn a_converted_cast_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "702/a-real-living-metal-vehicle-is-a-creature-only-on-your-turn",
    );
    each_action_undone_and_forked("702/a-real-converted-cast-with-odd-even-token-and-copy-convert");
    each_action_undone_and_forked(
        "701/a-real-convert-if-you-do-skips-when-cant-transform-blocks-it",
    );
    each_action_undone_and_forked("702/a-real-converted-spell-is-cast-from-exile-by-a-permission");
    each_action_undone_and_forked("702/a-real-converted-spell-is-cast-from-the-top-of-the-library");
    each_action_undone_and_forked(
        "702/a-real-converted-spell-is-cast-from-the-graveyard-by-a-permission",
    );
    each_action_undone_and_forked(
        "702/a-real-converted-spell-is-cast-from-graveyard-by-type-and-burns-artifact",
    );
    each_action_undone_and_forked(
        "702/a-real-converted-spell-burns-a-once-each-turn-library-permission",
    );
    each_action_undone_and_forked("702/a-real-converted-spell-from-exile-spends-mana-of-any-type");
    each_action_undone_and_forked(
        "702/a-real-converted-spell-uses-its-front-mana-value-for-a-library-permission",
    );
    each_action_undone_and_forked(
        "702/a-real-converted-spell-below-a-library-mana-value-limit-is-refused",
    );
    each_action_undone_and_forked("702/a-real-disturb-aura-uses-its-front-mana-value-for-a-tax");
    each_action_undone_and_forked("702/a-real-converted-spell-uses-up-a-one-spell-permission");
    each_action_undone_and_forked("702/a-real-converted-vehicle-uses-up-a-one-spell-permission");
    each_action_undone_and_forked("702/a-real-converted-cast-uses-up-a-once-each-turn-permission");
    each_action_undone_and_forked("702/a-real-aftermath-beside-a-one-spell-permission-keeps-it");
    each_action_undone_and_forked(
        "702/a-real-converted-artifact-choice-burns-a-per-kind-permission",
    );
    each_action_undone_and_forked("702/a-real-converted-choice-burns-a-one-card-permission");
    each_action_undone_and_forked("702/a-real-creature-choice-burns-a-per-kind-permission");
    each_action_undone_and_forked("702/a-real-artifact-choice-burns-a-per-kind-permission");
    each_action_undone_and_forked(
        "702/a-real-three-permissions-spend-only-the-chosen-once-a-turn-use",
    );
    each_action_undone_and_forked(
        "702/a-real-three-permissions-spend-only-the-chosen-per-kind-use",
    );
    each_action_undone_and_forked(
        "702/a-real-counted-permission-spends-on-one-of-two-converted-cards",
    );
    each_action_undone_and_forked("702/a-real-one-card-choice-keeps-both-per-kind-permissions");
}
