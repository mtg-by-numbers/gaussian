// group: EngCaused + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_caused`: wrong engines for "a spell or ability causes" (CR 603.2,
//! 608.2). An engine point in `gx-core` (`POINTS`) or a wrong compile (`toggle`, read by `cr_compile`'s
//! `compile_toggle`); compiled in a debug build only.

group! {
    EngCaused;
    /// An event that no spell or ability causes is heard (wrong, CR 603.2).
    CausedHearsEveryEvent,
    /// What a mana ability does as another spell resolves is that spell's doing (wrong, CR 605.3b).
    CostIsCausedByWhatResolves,
    /// "Causes its controller to shuffle" hears any player shuffle (wrong, CR 603.2).
    CausedByAnotherPlayer,
    /// A card that is shuffled into a library instead of dying was shuffled by no ability (wrong, CR 614.6).
    ReplacingShuffleIsUncaused,
    /// Any spell or ability is the white instant or sorcery spell that is asked for (wrong, CR 603.2).
    CausedByAnySpell,
    /// Two effects that shuffle one library at the same time are heard as one shuffle (wrong, CR 701.24f).
    ShufflesAtOnceAreOne,
    /// "Return this card from your graveyard" returns a card that was discarded into exile (wrong, CR 701.9c).
    OwnDiscardReturnsFromAnywhere,
}

/// The `gx_state::mutant::on` name each engine variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CausedHearsEveryEvent, "caused-hears-every-event"),
    (
        M::CostIsCausedByWhatResolves,
        "cost-is-caused-by-what-resolves",
    ),
    (M::CausedByAnotherPlayer, "caused-by-another-player"),
    (
        M::ReplacingShuffleIsUncaused,
        "replacing-shuffle-is-uncaused",
    ),
    (M::ShufflesAtOnceAreOne, "shuffles-at-once-are-one"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::CausedByAnySpell => Some("caused-by-any-spell"),
        M::OwnDiscardReturnsFromAnywhere => Some("own-discard-returns-from-anywhere"),
        _ => None,
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: the CR ids and the scenario stems each must kill
/// on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CausedHearsEveryEvent,
        &["702.15b", "701.9a", "514.1"],
        &[
            "a-real-creature-hears-no-combat-damage-with-lifelink",
            "a-real-artifact-card-its-owners-own-ability-discards-makes-no-token",
            "a-real-enchantment-hears-no-discard-of-its-controllers-own-or-of-the-turn",
        ],
    ),
    (
        M::CostIsCausedByWhatResolves,
        &["605.3b"],
        &["a-real-creature-hears-no-life-from-mana-made-while-a-white-spell-resolves"],
    ),
    (
        M::CausedByAnotherPlayer,
        &["603.2"],
        &[
            "a-real-artifact-damages-the-owner-a-spell-of-another-player-makes-shuffle",
            "a-real-enchantment-hears-no-search-a-spell-of-another-player-offers",
        ],
    ),
    (
        M::ReplacingShuffleIsUncaused,
        &["614.6"],
        &["a-real-artifact-hears-a-card-that-shuffles-itself-away-as-it-dies"],
    ),
    (
        M::CausedByAnySpell,
        &["105.2", "113.1"],
        &[
            "a-real-creature-hears-no-red-spell-with-lifelink",
            "a-real-creature-hears-no-white-permanent-cause-its-controller-to-gain-life",
            "a-real-creature-hears-no-triggered-ability-of-a-white-instant-card",
        ],
    ),
    (
        M::ShufflesAtOnceAreOne,
        &["701.24f"],
        &[
            "a-real-artifact-hears-each-of-two-shuffles-of-one-library-at-the-same-time",
            "a-real-creature-hears-each-of-two-discarded-cards-shuffle-its-owners-library",
        ],
    ),
    (
        M::OwnDiscardReturnsFromAnywhere,
        &["701.9c"],
        &[
            "a-real-creature-card-an-opponent-has-discarded-into-exile-stays-there",
            "a-real-instant-card-an-opponent-has-discarded-into-exile-gives-life-and-stays-there",
        ],
    ),
];

/// Where each wrong engine's branch lives.
pub const HOMES: &[(M, &str)] = &[
    (M::CausedHearsEveryEvent, "gx-core::trigger::cond::caused"),
    (M::CostIsCausedByWhatResolves, "gx-core::control::cause"),
    (M::CausedByAnotherPlayer, "gx-core::trigger::cond::caused"),
    (
        M::ReplacingShuffleIsUncaused,
        "gx-core::trigger::cond::caused",
    ),
    (M::CausedByAnySpell, "gx-compile::routine::flow::row"),
    (M::ShufflesAtOnceAreOne, "gx-core::act::shuffle"),
    (M::OwnDiscardReturnsFromAnywhere, "gx-front::lower::discard"),
];
