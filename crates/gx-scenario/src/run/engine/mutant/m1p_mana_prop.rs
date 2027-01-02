// group: M1pManaProp + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::m1p_mana_prop`: the wrong engines of mana that pays only what a row of the
//! program's table says (CR 106.6), each a branch behind `gx_state::mutant::on` in `gx-core::control::admit`
//! (docs/hld/16-scenarios.md, "Engine points"). Debug builds only.

group! {
    M1pManaProp;
    /// Mana for some spells pays for every spell (wrong, CR 106.6). Point `mana-row-pays-any-spell`.
    RowPaysAnySpell,
    /// A listing's answer for one copy of a card is taken for the others, though restricted mana pays for one of
    /// them alone (wrong, CR 106.6). Point `mana-answer-of-another-copy`.
    AnswerOfAnotherCopy,
    /// Mana for spells with flashback does not pay for one cast with a flashback it was given (wrong, CR 106.6,
    /// 702.34a). Point `mana-given-flashback-unread`.
    GivenFlashbackUnread,
    /// Mana for one named cost, as an equip ability, pays any cost (wrong, CR 106.6). Point
    /// `mana-named-cost-is-any`.
    NamedCostIsAny,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RowPaysAnySpell, "mana-row-pays-any-spell"),
    (M::AnswerOfAnotherCopy, "mana-answer-of-another-copy"),
    (M::GivenFlashbackUnread, "mana-given-flashback-unread"),
    (M::NamedCostIsAny, "mana-named-cost-is-any"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::RowPaysAnySpell,
    &["106.6"],
    &[
            "a-real-acolytes-mana-pays-disturb-costs-instants-and-sorceries",
            "a-real-ashlings-back-gives-mana-for-spells-of-value-four-or-more",
            "a-real-augurs-mana-foretells-a-card-and-pays-instants-and-sorceries",
            "a-real-boards-mana-pays-instants-sorceries-demons-and-spirits",
            "a-real-class-lets-creatures-pay-instants-sorceries-and-class-levels",
            "a-real-dragoons-mana-pays-equipment-spells-and-equip-abilities",
            "a-real-drones-mana-pays-colorless-spells-abilities-and-costs-with-c",
            "a-real-frogs-mana-pays-large-creature-spells-and-those-with-x",
            "a-real-gossips-mana-pays-face-down-spells-and-turns-creatures-up",
            "a-real-gossips-mana-turns-a-creature-face-up",
            "a-real-lands-second-mana-pays-abilities-of-land-sources-only",
            "a-real-lands-second-mana-pays-knight-and-equipment-spells-only",
            "a-real-peepers-mana-pays-enchantments-doors-and-turning-up",
            "a-real-peepers-mana-unlocks-a-door",
            "a-real-ronins-life-pays-equipment-spells-and-equip-abilities-once-a-turn",
            "a-real-stones-second-mana-pays-power-up-abilities-only",
            "a-real-weavemasters-mana-pays-elf-spells-and-abilities-of-elves",
            "a-real-zealots-second-mana-turns-permanents-face-up-only",
            "a-real-advisors-artifacts-pay-the-copy-on-an-adventure-listed-first",
            "a-real-advisors-artifacts-pay-the-copy-on-an-adventure-listed-last",
            "a-real-demons-mana-pays-the-graveyard-copy-and-not-the-one-in-the-hand",
            "a-real-lotus-mana-does-not-pay-for-another-players-commander",
            "a-real-lotus-mana-pays-the-commander-in-a-hand-and-not-its-copy",
            "a-real-runaways-mana-pays-the-copy-on-an-adventure-listed-first",
            "a-real-runaways-mana-pays-the-copy-on-an-adventure-listed-last",
            "a-real-watchs-mana-pays-the-copy-on-an-adventure-listed-first",
            "a-real-watchs-mana-pays-the-copy-on-an-adventure-listed-last",
            "a-real-advisors-artifacts-pay-spells-from-anywhere-but-the-hand",
            "a-real-altars-mana-pays-spells-with-flashback-from-a-graveyard-only",
            "a-real-camps-mana-pays-party-spells-and-abilities-of-party-permanents",
            "a-real-cats-mana-pays-elemental-and-one-named-planeswalker-type",
            "a-real-chambers-mana-pays-alien-spells-and-abilities-only",
            "a-real-demons-mana-pays-spells-from-its-players-graveyard-only",
            "a-real-dragon-creature-mana-pays-no-kindred-spell",
            "a-real-dwarfs-mana-pays-dwarf-equipment-and-saga-spells-only",
            "a-real-explorers-mana-pays-spells-of-value-five-or-with-x-only",
            "a-real-halls-mana-of-any-colour-pays-legendary-spells-only",
            "a-real-hangars-mana-pays-a-pilot-or-vehicle-spell-only",
            "a-real-keeps-colourless-mana-pays-legendary-spells-only",
            "a-real-lairs-mana-pays-a-ninja-or-turtle-spell-only",
            "a-real-lotus-mana-pays-the-commander-only",
            "a-real-maelstroms-mana-pays-a-dragon-spell-and-an-omen-spell",
            "a-real-nests-mana-pays-coloured-spells-without-x-only",
            "a-real-retreats-mana-pays-outlaw-spells-and-outlaw-cards-of-any-zone",
            "a-real-rites-mana-pays-vampire-cleric-and-demon-spells-only",
            "a-real-robots-mana-pays-aura-and-equipment-spells-but-no-equip-cost",
            "a-real-runaways-mana-pays-everything-but-spells-from-the-hand",
            "a-real-sages-mana-pays-a-colourless-spell-and-any-ability",
            "a-real-stable-hands-mana-pays-a-mount-or-vehicle-spell-only",
            "a-real-surges-mana-pays-artifact-and-creature-spells-only",
            "a-real-temples-mana-pays-colourless-eldrazi-spells-and-permanents-only",
            "a-real-thiefs-mana-pays-spells-its-player-does-not-own",
            "a-real-turbines-mana-pays-abilities-and-no-spell",
            "a-real-watchs-mana-pays-spells-from-exile-only",
            "mana-barred-from-nonartifact-spells-pays-an-artifact-spell-only",
            "mana-for-colourless-spells-pays-a-colourless-spell-only",
            "mana-for-devoid-spells-pays-a-devoid-spell-only",
            "mana-for-multicoloured-spells-pays-a-multicoloured-spell-only",
        ],
), (
    M::AnswerOfAnotherCopy,
    &["106.6"],
    &[
            "a-real-advisors-artifacts-pay-the-copy-on-an-adventure-listed-first",
            "a-real-advisors-artifacts-pay-the-copy-on-an-adventure-listed-last",
            "a-real-lotus-mana-pays-the-commander-in-a-hand-and-not-its-copy",
            "a-real-runaways-mana-casts-the-copy-on-an-adventure-beside-one-in-the-hand",
            "a-real-runaways-mana-pays-the-copy-on-an-adventure-listed-first",
            "a-real-runaways-mana-pays-the-copy-on-an-adventure-listed-last",
            "a-real-watchs-mana-pays-the-copy-on-an-adventure-listed-first",
            "a-real-watchs-mana-pays-the-copy-on-an-adventure-listed-last",
        ],
), (
    M::GivenFlashbackUnread,
    &["106.6"],
    &[
            "a-real-altar-is-tapped-for-a-spell-with-a-flashback-it-was-given",
            "a-real-altars-mana-is-spent-on-the-given-flashback-first",
            "a-real-altars-mana-pays-a-spell-with-a-flashback-given-to-all",
            "a-real-altars-mana-pays-a-spell-with-a-flashback-it-was-given",
            "a-real-altars-mana-pays-the-given-flashback-of-a-card-that-escapes",
        ],
), (
    M::NamedCostIsAny,
    &["106.6"],
    &[
            "a-real-acolytes-mana-pays-disturb-costs-instants-and-sorceries",
            "a-real-augurs-mana-does-not-turn-a-creature-face-up",
            "a-real-augurs-mana-foretells-a-card-and-pays-instants-and-sorceries",
            "a-real-class-lets-creatures-pay-instants-sorceries-and-class-levels",
            "a-real-dragoons-mana-pays-equipment-spells-and-equip-abilities",
            "a-real-drones-mana-pays-colorless-spells-abilities-and-costs-with-c",
            "a-real-gossips-mana-pays-face-down-spells-and-turns-creatures-up",
            "a-real-gossips-mana-turns-a-creature-face-up",
            "a-real-peepers-mana-pays-enchantments-doors-and-turning-up",
            "a-real-peepers-mana-unlocks-a-door",
            "a-real-ronins-life-pays-equipment-spells-and-equip-abilities-once-a-turn",
            "a-real-stones-second-mana-pays-power-up-abilities-only",
            "a-real-zealots-second-mana-turns-permanents-face-up-only",
        ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RowPaysAnySpell, "gx-core::control::admit"),
    (M::AnswerOfAnotherCopy, "gx-core::control::cast"),
    (M::GivenFlashbackUnread, "gx-core::control::admit"),
    (M::NamedCostIsAny, "gx-core::control::admit"),
];
