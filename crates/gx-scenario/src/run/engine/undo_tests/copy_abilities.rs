//! Undo, fork, save and load of copies whose exception gives them an ability (CR 707.9a): a token and
//! a creature that entered as a copy of it. The games are the scenario files'.

use super::*;

#[test]
fn a_copy_of_a_token_with_an_ability_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "707/a-real-token-copy-has-the-ability-of-its-exception-and-so-has-a-copy-of-it",
    );
}

#[test]
fn a_creature_that_entered_as_a_copy_with_an_ability_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "707/a-real-creature-that-entered-as-a-copy-uses-the-ability-of-its-exception",
    );
}

#[test]
fn a_permanent_that_becomes_a_copy_with_exceptions_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "707/a-real-creature-that-becomes-a-copy-keeps-the-ability-that-made-it",
    );
    each_action_undone_and_forked("707/a-real-creature-is-a-copy-until-its-controllers-next-turn");
    each_action_undone_and_forked(
        "707/a-real-creature-that-pays-to-become-a-copy-has-the-whole-ability-again",
    );
}

#[test]
fn damage_heard_by_a_copy_of_the_same_name_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "707/a-real-copy-hears-the-damage-of-each-creature-of-the-copied-name",
    );
}

#[test]
fn copies_with_other_types_and_supertypes_are_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "707/a-real-artifact-that-entered-as-a-copy-of-a-creature-loses-that-type",
    );
    each_action_undone_and_forked(
        "704/a-real-copy-that-is-legendary-and-keeps-its-name-meets-the-legend-rule",
    );
    each_action_undone_and_forked(
        "707/a-real-token-copy-that-is-a-frog-has-no-other-creature-type",
    );
    each_action_undone_and_forked(
        "707/a-real-vehicle-enters-as-a-copy-that-is-a-vehicle-artifact-only",
    );
}

/// The mana ability of a basic land type goes with the type and comes back with it (CR 305.6).
#[test]
fn a_land_creatures_mana_without_its_land_type_is_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "305/a-real-copy-of-a-land-creature-that-is-only-an-artifact-has-no-land-types-mana",
    );
    each_action_undone_and_forked(
        "305/a-land-creature-that-is-an-enchantment-alone-loses-its-land-types-mana",
    );
}

#[test]
fn copies_of_spells_with_exceptions_are_undone_saved_and_loaded() {
    each_action_undone_and_forked(
        "702/a-real-spell-copy-that-is-red-cannot-target-a-creature-with-protection-from-red",
    );
    each_action_undone_and_forked(
        "707/a-real-copy-with-an-exception-is-made-of-a-spell-that-was-countered",
    );
    each_action_undone_and_forked(
        "707/a-real-copy-of-a-kicked-creature-spell-is-an-artifact-too-and-was-kicked",
    );
    each_action_undone_and_forked("707/a-real-copied-creature-spell-is-a-spirit-with-another-size");
}

/// The question which card in a graveyard it copies, its own counters beside the copied ones, and a second
/// question after the first (CR 614.12a, 614.12, 707.5).
#[test]
fn entries_as_a_copy_that_add_something_are_undone_saved_and_loaded() {
    for name in [
        "707/a-real-creature-with-exceptions-copies-a-card-in-a-graveyard",
        "614/a-real-copier-with-x-has-x-counters-beside-those-of-the-copied-card",
        "614/a-real-copy-of-a-creature-you-control-has-a-shield-counter",
        "707/a-real-copier-that-copies-a-copier-has-only-the-counters-of-the-last-text",
    ] {
        each_action_undone_and_forked(name);
    }
}
