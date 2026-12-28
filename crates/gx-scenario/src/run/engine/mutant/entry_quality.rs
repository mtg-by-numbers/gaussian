// group: EntryQuality + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::entry_quality`: wrong engines for a card type, a land type and
//! odd or even chosen as a permanent enters (`gx-prog::chosen`). Compiled in a debug build only.

group! {
    EntryQuality;
    /// The card type its source chose is no quality of a spell or permanent (CR 607.2d).
    CardTypeUnread,
    /// Odd is read as even and even as odd (CR 607.2d).
    ParityFlipped,
    /// Each card type can be chosen where the card names some (CR 607.2d).
    ListIgnored,
    /// A land that is the chosen type keeps its other land types (CR 305.7).
    LandTypeAdds,
    /// A protection forgets which mana values its source chose (CR 607.2d).
    ParityUnkept,
    /// X is announced as if it did not change whether a mana value is odd (CR 202.3e).
    ParityIgnoresX,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CardTypeUnread, "chosen-card-type-unread"),
    (M::ParityFlipped, "chosen-parity-flipped"),
    (M::ListIgnored, "entry-choice-list-ignored"),
    (M::LandTypeAdds, "chosen-land-type-adds"),
    (M::ParityUnkept, "granted-parity-unkept"),
    (M::ParityIgnoresX, "parity-ignores-x"),
];

/// No engine point is rule-wide.
pub const ALL: &[(M, &[&str])] = &[];

/// The CR ids and the scenarios each must fail on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CardTypeUnread,
        &["607.2d"],
        &[
            "a-real-artifact-that-chose-artifact-makes-that-spell-cheaper",
            "a-real-artifact-that-chose-creature-makes-that-spell-cheaper",
            "a-real-artifact-that-chose-enchantment-makes-that-spell-cheaper",
            "a-real-artifact-that-chose-instant-makes-that-spell-cheaper",
            "a-real-artifact-that-chose-sorcery-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-artifact-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-battle-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-enchantment-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-instant-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-kindred-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-planeswalker-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-sorcery-makes-that-spell-cheaper",
            "a-real-creature-that-chose-artifact-stops-those-spells-for-each-player",
            "a-real-creature-that-chose-enchantment-stops-those-spells-for-each-player",
            "a-real-creature-that-chose-instant-stops-those-spells-for-each-player",
            "a-real-creature-that-chose-sorcery-stops-those-spells-for-each-player",
            "a-real-creature-that-chose-planeswalker-stops-those-spells-for-each-player",
        ],
    ),
    (
        M::ParityFlipped,
        &["607.2d"],
        &[
            "a-real-halfling-that-chose-odd-sees-only-those-spells",
            "a-real-soldier-that-chose-odd-has-protection-from-those-mana-values",
            "a-real-soldier-that-chose-odd-is-a-target-only-of-the-x-that-gives-the-other-value",
            "a-real-halfling-that-chose-even-sees-only-those-spells",
            "a-real-soldier-that-chose-even-has-protection-from-those-mana-values",
            "a-real-soldier-that-chose-even-is-a-target-only-of-the-x-that-gives-the-other-value",
            "a-real-creature-among-four-players-that-chose-odd-is-no-target-of-an-odd-spell",
        ],
    ),
    (
        M::ListIgnored,
        &["607.2d"],
        &[
            "a-real-artifact-that-chose-artifact-makes-that-spell-cheaper",
            "a-real-artifact-that-chose-creature-makes-that-spell-cheaper",
            "a-real-artifact-that-chose-enchantment-makes-that-spell-cheaper",
            "a-real-artifact-that-chose-instant-makes-that-spell-cheaper",
            "a-real-artifact-that-chose-sorcery-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-artifact-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-battle-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-enchantment-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-instant-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-kindred-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-planeswalker-makes-that-spell-cheaper",
            "a-real-wizard-that-chose-sorcery-makes-that-spell-cheaper",
            "a-real-creature-that-chose-artifact-stops-those-spells-for-each-player",
            "a-real-creature-that-chose-enchantment-stops-those-spells-for-each-player",
            "a-real-creature-that-chose-instant-stops-those-spells-for-each-player",
            "a-real-creature-that-chose-sorcery-stops-those-spells-for-each-player",
            "a-real-creature-that-chose-planeswalker-stops-those-spells-for-each-player",
            "a-real-enchantment-that-chose-island-gains-life-for-an-opponents-tap",
            "a-real-enchantment-that-chose-swamp-gains-life-for-an-opponents-tap",
        ],
    ),
    (
        M::LandTypeAdds,
        &["305.7"],
        &[
            "a-real-mirage-aura-that-chose-plains-makes-its-land-that-type",
            "a-real-mirage-aura-that-chose-island-makes-its-land-that-type",
            "a-real-mirage-aura-that-chose-swamp-makes-its-land-that-type",
            "a-real-mirage-aura-that-chose-mountain-makes-its-land-that-type",
            "a-real-mirage-aura-that-chose-forest-makes-its-land-that-type",
            "a-real-rime-aura-that-chose-plains-makes-its-land-that-type",
            "a-real-rime-aura-that-chose-island-makes-its-land-that-type",
            "a-real-rime-aura-that-chose-swamp-makes-its-land-that-type",
            "a-real-rime-aura-that-chose-mountain-makes-its-land-that-type",
            "a-real-rime-aura-that-chose-forest-makes-its-land-that-type",
        ],
    ),
    (
        M::ParityUnkept,
        &["607.2d"],
        &[
            "a-real-soldier-that-chose-odd-has-protection-from-those-mana-values",
            "a-real-soldier-that-chose-odd-is-a-target-only-of-the-x-that-gives-the-other-value",
            "a-real-soldier-that-chose-even-has-protection-from-those-mana-values",
            "a-real-soldier-that-chose-even-is-a-target-only-of-the-x-that-gives-the-other-value",
            "a-real-creature-among-four-players-that-chose-odd-is-no-target-of-an-odd-spell",
        ],
    ),
    (
        M::ParityIgnoresX,
        &["702.16b"],
        &[
            "a-real-soldier-that-chose-odd-is-a-target-only-of-the-x-that-gives-the-other-value",
            "a-real-soldier-that-chose-even-is-a-target-only-of-the-x-that-gives-the-other-value",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CardTypeUnread, "gx-view::chars::chosen"),
    (M::ParityFlipped, "gx-view::chars::chosen"),
    (M::ListIgnored, "gx-core::control::choose::chosen"),
    (M::LandTypeAdds, "gx-view::chars::chosen"),
    (M::ParityUnkept, "gx-view::chars::granted"),
    (M::ParityIgnoresX, "gx-view::chars::protect"),
];
