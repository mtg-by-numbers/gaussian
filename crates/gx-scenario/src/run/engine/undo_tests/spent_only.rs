//! Undo, fork, save and load of mana that is spent only on some spells and abilities: the class of each unit in
//! the pool, and what it pays for afterwards (`gx-core::control::admit::masks`; CR 106.6, 734.1).

use super::*;

#[test]
fn mana_spent_only_on_some_things_is_undone_saved_and_loaded() {
    for name in [
        "106/a-real-dwarfs-mana-pays-dwarf-equipment-and-saga-spells-only",
        "106/a-real-robots-mana-pays-aura-and-equipment-spells-but-no-equip-cost",
        "106/a-real-cats-mana-pays-elemental-and-one-named-planeswalker-type",
        "106/a-real-hangars-mana-pays-a-pilot-or-vehicle-spell-only",
        "106/a-real-lairs-mana-pays-a-ninja-or-turtle-spell-only",
        "106/a-real-stable-hands-mana-pays-a-mount-or-vehicle-spell-only",
        "106/a-real-rites-mana-pays-vampire-cleric-and-demon-spells-only",
        "106/a-real-maelstroms-mana-pays-a-dragon-spell-and-an-omen-spell",
        "106/a-real-chambers-mana-pays-alien-spells-and-abilities-only",
        "106/a-real-camps-mana-pays-party-spells-and-abilities-of-party-permanents",
        "106/a-real-retreats-mana-pays-outlaw-spells-and-outlaw-cards-of-any-zone",
        "106/a-real-temples-mana-pays-colourless-eldrazi-spells-and-permanents-only",
        "106/a-real-turbines-mana-pays-abilities-and-no-spell",
        "106/a-real-surges-mana-pays-artifact-and-creature-spells-only",
        "106/a-real-explorers-mana-pays-spells-of-value-five-or-with-x-only",
        "106/a-real-nests-mana-pays-coloured-spells-without-x-only",
        "106/a-real-halls-mana-of-any-colour-pays-legendary-spells-only",
        "106/a-real-keeps-colourless-mana-pays-legendary-spells-only",
        "106/a-real-lotus-mana-pays-the-commander-only",
        "106/a-real-altars-mana-pays-spells-with-flashback-from-a-graveyard-only",
        "106/a-real-demons-mana-pays-spells-from-its-players-graveyard-only",
        "106/a-real-watchs-mana-pays-spells-from-exile-only",
        "106/a-real-runaways-mana-pays-everything-but-spells-from-the-hand",
        "106/a-real-advisors-artifacts-pay-spells-from-anywhere-but-the-hand",
        "106/a-real-thiefs-mana-pays-spells-its-player-does-not-own",
        "106/a-real-sages-mana-pays-a-colourless-spell-and-any-ability",
        "106/a-real-acolytes-mana-pays-disturb-costs-instants-and-sorceries",
        "106/a-real-ashlings-back-gives-mana-for-spells-of-value-four-or-more",
        "106/a-real-augurs-mana-does-not-turn-a-creature-face-up",
        "106/a-real-augurs-mana-foretells-a-card-and-pays-instants-and-sorceries",
        "106/a-real-boards-mana-pays-instants-sorceries-demons-and-spirits",
        "106/a-real-champions-mana-pays-abilities-and-no-spell-or-special-action",
        "106/a-real-class-lets-creatures-pay-instants-sorceries-and-class-levels",
        "106/a-real-companions-mana-pays-noncreature-spells-only",
        "106/a-real-conquerors-mana-counts-the-cards-drawn-this-turn",
        "106/a-real-dragoons-mana-pays-equipment-spells-and-equip-abilities",
        "106/a-real-drones-mana-pays-colorless-spells-abilities-and-costs-with-c",
        "106/a-real-emperors-mana-pays-noncreature-spells-only",
        "106/a-real-frogs-mana-pays-large-creature-spells-and-those-with-x",
        "106/a-real-furnace-pays-artifact-spells-and-abilities-of-artifacts",
        "106/a-real-gossips-mana-pays-face-down-spells-and-turns-creatures-up",
        "106/a-real-gossips-mana-turns-a-creature-face-up",
        "106/a-real-lands-second-mana-pays-abilities-of-land-sources-only",
        "106/a-real-lands-second-mana-pays-knight-and-equipment-spells-only",
        "106/a-real-leaders-frogs-make-mana-for-creature-spells-only",
        "106/a-real-peepers-mana-pays-enchantments-doors-and-turning-up",
        "106/a-real-peepers-mana-unlocks-a-door",
        "106/a-real-ritual-of-a-sacrificed-creature-pays-creature-spells-only",
        "106/a-real-ronins-life-pays-equipment-spells-and-equip-abilities-once-a-turn",
        "106/a-real-stones-second-mana-pays-power-up-abilities-only",
        "106/a-real-vehicles-four-mana-pay-abilities-only",
        "106/a-real-weavemasters-mana-pays-elf-spells-and-abilities-of-elves",
        "106/a-real-zealots-second-mana-turns-permanents-face-up-only",
        "106/two-real-drones-pay-a-cost-with-c-as-a-trigger-resolves",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// Mana for a special action, or for no such cost, against a cost with hybrid symbols (`gx-core::control::activate::flex`;
/// CR 106.6, 116.2b, 734.1).
#[test]
fn hybrid_costs_of_no_ability_are_undone_saved_and_loaded() {
    for name in [
        "106/a-real-gossips-mana-turns-up-a-creature-with-a-hybrid-disguise-cost",
        "106/mana-for-abilities-does-not-pay-a-hybrid-cost-asked-for-as-a-trigger-resolves",
        "106/mana-for-abilities-does-not-turn-up-a-hybrid-disguise",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// The announced X that only mana of one colour pays for (`gx-core::control::activate::xcost`; CR 107.3a, 734.1).
#[test]
fn an_x_of_one_colour_is_undone_saved_and_loaded() {
    for name in [
        "107/a-real-dragons-x-is-paid-with-red-mana-of-lands",
        "107/a-real-pestilence-takes-only-black-mana-for-its-x",
        "107/a-real-pestilence-with-no-black-mana-is-activated-for-zero",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// The doors a number counts, and the mana for doors and Rooms (`gx-state::facts::open_doors`; CR 709.5, 106.6,
/// 734.1).
#[test]
fn counted_doors_and_their_mana_are_undone_saved_and_loaded() {
    for name in [
        "106/a-real-room-adds-red-mana-for-rooms-and-doors-in-the-first-main-phase",
        "709/a-real-room-counts-each-unlocked-door-as-its-token-is-made",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// What mana gives a spell it is spent on, and the trigger it makes (`gx-core::mana::rider`; CR 106.6, 603.7a, 903.8,
/// 734.1).
#[test]
fn what_mana_does_to_a_spell_is_undone_saved_and_loaded() {
    for name in [
        "106/a-copy-of-the-spell-a-real-shelters-mana-was-spent-on-can-be-countered",
        "106/a-real-goggles-trigger-copies-a-spell-that-was-countered",
        "106/a-real-palaces-mana-counts-the-casts-of-the-commander",
        "106/each-unit-of-a-real-specialists-mana-puts-a-counter-on-the-creature",
        "106/each-unit-of-the-mana-that-copies-makes-a-copy",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// Unspent mana as a step ends (`gx-core::control::step::pool`; CR 106.4, 500.5, 616.1, 734.1): the question what it
/// becomes, the life it costs, and a creature whose size it is, also while the mana pays for a spell.
#[test]
fn unspent_mana_that_changes_costs_life_or_is_counted_is_undone_saved_and_loaded() {
    for name in [
        "500/a-real-king-keeps-unspent-mana-as-red-from-phase-to-phase",
        "106/a-real-king-flies-while-six-mana-is-unspent",
        "106/a-real-king-counts-restricted-mana-and-keeps-its-restriction",
        "106/a-real-locus-grows-with-each-unspent-mana",
        "616/a-real-player-chooses-which-type-unspent-mana-becomes",
        "106/lost-mana-costs-each-player-life-once",
        "500/a-real-kings-combat-mana-that-was-kept-goes-with-its-rules",
        "616/a-real-kings-combat-mana-that-was-kept-is-asked-for-later",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// Mana of a colour among some objects or in any combination of two (CR 106.1, 106.5, 734.1).
#[test]
fn mana_of_a_colour_among_objects_is_undone_saved_and_loaded() {
    for name in [
        "105/a-real-elder-adds-one-mana-for-each-colour-among-its-players-permanents",
        "105/a-real-tender-adds-one-mana-of-each-colour-among-its-players-permanents",
        "105/a-real-offering-adds-a-colour-of-the-cards-it-exiled",
        "105/a-real-imprint-mox-adds-a-colour-of-the-card-it-exiled",
        "605/a-real-forest-is-sacrificed-for-three-mana-of-two-colours",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// Limited mana that makes its spell uncounterable, and a counted amount of one of two colours (CR 106.6, 605.3b, 734.1).
#[test]
fn mana_that_shields_its_spell_and_a_count_of_two_colours_are_undone_saved_and_loaded() {
    for name in [
        "106/a-real-sprouts-mana-makes-a-legendary-spell-uncounterable",
        "605/a-real-bride-adds-green-or-white-for-each-other-creature",
    ] {
        each_action_undone_and_forked(name);
    }
}

/// A "tapped for mana" trigger whose mana is of a chosen colour or counted (`gx-core::control::activate::mana_trigger`;
/// CR 605.4a, 607.2d, 734.1).
#[test]
fn mana_that_a_trigger_adds_as_a_land_is_tapped_is_undone_saved_and_loaded() {
    for name in [
        "605/a-real-growths-chosen-colour-is-added-for-the-lands-controller",
        "605/a-real-bloom-adds-the-colour-chosen-as-it-entered",
        "605/a-real-aura-adds-green-for-each-elf-of-every-player",
    ] {
        each_action_undone_and_forked(name);
    }
}
