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
    ] {
        each_action_undone_and_forked(name);
    }
}
