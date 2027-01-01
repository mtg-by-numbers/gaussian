// group: KwActHeard + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::kw_act_heard`: wrong engines for the keyword
//! actions that are heard even when some or all of their steps were impossible
//! (CR 701.22d, 701.25d, 701.44b, 701.47b; #2394). An engine point in `gx-core`
//! (`POINTS`) or a wrong compile (`toggle`, read by `cr_compile`'s
//! `compile_toggle`); compiled in a debug build only.

group! {
    KwActHeard;
    /// A scry or surveil of an empty library is not heard (wrong, CR 701.22d,
    /// 701.25d).
    LookEmptyLibraryNotHeard,
    /// A permanent that explored is not heard (wrong, CR 701.44b).
    ExploreEventDropped,
    /// A player who amassed is not heard (wrong, CR 701.47b).
    AmassNotHeard,
    /// A player who proliferated is not heard (wrong, CR 701.34a).
    ProliferateNotHeard,
    /// "For the first time each turn" is "only once each turn" (wrong, CR 603.2).
    FirstSurveilIsOnceEachTurn,
    /// A trigger that names a sort of ability hears any ability (wrong, CR 603.2).
    ActivatedSortIgnored,
    /// A mana ability of the sort named is not heard (wrong, CR 603.2, 605.1a).
    ManaAbilityOfASortUnheard,
    /// A permanent that its own cost takes as it is tapped for mana is not heard (wrong, CR 113.7a).
    TappedForgetsASourceThatLeft,
    /// A permanent tapped for a mana ability that made no mana is heard (wrong, CR 106.12a).
    TappedThatMadeNone,
    /// The mana a mana ability made before it stopped for a replacement choice is not heard (wrong, CR 106.12a).
    ManaBeforeAChoiceForgotten,
    /// A tap for mana is heard as an activation of its own beside the ability's (wrong, CR 602.2, 106.12).
    TapForManaIsAnActivationToo,
    /// A mana ability whose cost took its source is not heard as an activation (wrong, CR 602.2, 113.7a).
    ActivationForgetsASourceThatLeft,
    /// Of the mana abilities whose source is taken away only the one on top is heard (wrong, CR 602.2b, 605.3b).
    ActivationOfTheTopAbilityAlone,
}

/// The `gx_state::mutant::on` name each engine variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::LookEmptyLibraryNotHeard, "look-empty-library-not-heard"),
    (M::ActivatedSortIgnored, "activated-sort-ignored"),
    (
        M::ManaAbilityOfASortUnheard,
        "mana-ability-of-a-sort-unheard",
    ),
    (
        M::TappedForgetsASourceThatLeft,
        "tapped-for-mana-forgets-a-source-that-left",
    ),
    (M::TappedThatMadeNone, "tapped-for-mana-that-made-none"),
    (
        M::ManaBeforeAChoiceForgotten,
        "mana-before-a-replacement-choice-forgotten",
    ),
    (
        M::TapForManaIsAnActivationToo,
        "tap-for-mana-is-an-activation-too",
    ),
    (
        M::ActivationForgetsASourceThatLeft,
        "activation-forgets-a-source-that-left",
    ),
    (
        M::ActivationOfTheTopAbilityAlone,
        "activation-of-the-top-ability-alone",
    ),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::ExploreEventDropped => Some("explore-not-heard"),
        M::AmassNotHeard => Some("amass-not-heard"),
        M::ProliferateNotHeard => Some("proliferate-not-heard"),
        M::FirstSurveilIsOnceEachTurn => Some("first-surveil-is-once-each-turn"),
        M::LookEmptyLibraryNotHeard | M::ActivatedSortIgnored | M::ManaAbilityOfASortUnheard
        | M::TappedForgetsASourceThatLeft
        | M::TappedThatMadeNone
        | M::ManaBeforeAChoiceForgotten
        | M::TapForManaIsAnActivationToo
        | M::ActivationForgetsASourceThatLeft
        | M::ActivationOfTheTopAbilityAlone => {
            None
        }
    }
}

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const GIVEN_UP: &str = "a-real-creature-given-up-to-pay-for-its-own-mana-is-still-heard";

/// Claim-scoped wrong engines: the CR ids and the scenario stems each must kill
/// on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::LookEmptyLibraryNotHeard,
        &["701.22d", "701.25d"],
        &[
            "a-scry-of-an-empty-library-is-still-heard",
            "a-surveil-of-an-empty-library-is-still-heard",
            "a-real-scry-of-an-empty-library-is-still-heard",
            "a-real-surveil-of-an-empty-library-is-still-heard",
        ],
    ),
    (
        M::ExploreEventDropped,
        &["701.44b"],
        &["a-real-explore-of-an-empty-library-is-still-heard"],
    ),
    (
        M::AmassNotHeard,
        &["701.47b"],
        &["a-real-amass-is-heard-once-the-army-grows"],
    ),
    (
        M::ProliferateNotHeard,
        &["603.3"],
        &["a-real-proliferate-is-heard-also-when-nothing-is-chosen"],
    ),
    (
        M::FirstSurveilIsOnceEachTurn,
        &["701.25d"],
        &["a-real-creature-that-comes-after-a-surveil-misses-the-first"],
    ),
    (
        M::ActivatedSortIgnored,
        &["702.177a"],
        &["a-real-ability-activated-only-once-is-no-exhaust-ability"],
    ),
    (
        M::TappedForgetsASourceThatLeft,
        &["113.3c"],
        &["a-real-land-sacrificed-for-its-own-mana-still-burns-who-tapped-it"],
    ),
    (
        M::ManaBeforeAChoiceForgotten,
        &["113.3c", "605.4a"],
        &[
            "a-real-tap-whose-own-damage-stops-for-a-choice-is-still-heard",
            "a-real-land-whose-own-damage-stops-for-a-choice-still-adds-the-extra-mana",
        ],
    ),
    (
        M::TappedThatMadeNone,
        &["113.3c"],
        &[
            "a-real-land-that-made-no-mana-burns-nobody",
        ],
    ),
    (
        M::ManaAbilityOfASortUnheard,
        &["605.3b"],
        &[
            "a-real-exhaust-mana-ability-is-heard-as-an-exhaust-ability",
            "a-real-elf-draws-for-the-first-ability-of-a-creature-each-turn",
            "a-real-elf-draws-before-the-spell-its-mana-paid-for",
            "a-real-elf-draws-for-its-own-ability-and-again-in-the-next-turn",
            "a-real-creature-costs-an-opponent-life-for-each-mana-ability-of-the-chosen-name",
        ],
    ),
    (
        M::TapForManaIsAnActivationToo,
        &["605.3b"],
        &["a-real-warrior-grows-once-for-an-elemental-tapped-and-sacrificed"],
    ),
    (
        M::ActivationForgetsASourceThatLeft,
        &["605.3b"],
        &[
            "a-real-warrior-grows-once-for-an-elemental-tapped-and-sacrificed",
            "a-real-warrior-grows-for-an-elemental-sacrificed-for-mana",
            GIVEN_UP,
        ],
    ),
    (
        M::ActivationForgetsASourceThatLeft,
        &["201.2a"],
        &["a-real-creature-costs-an-opponent-life-for-mana-of-a-sacrificed-source-of-the-chosen-name"],
    ),
    (
        M::ActivationOfTheTopAbilityAlone,
        &["605.3b"],
        &[GIVEN_UP],
    ),
];

/// Where each wrong engine's branch lives.
pub const HOMES: &[(M, &str)] = &[
    (M::LookEmptyLibraryNotHeard, "gx-core::exec::library"),
    (M::ExploreEventDropped, "gx-compile::routine::seam::explore"),
    (M::AmassNotHeard, "gx-compile::routine::seam::amass"),
    (M::ProliferateNotHeard, "gx-compile::routine::proliferate"),
    (M::FirstSurveilIsOnceEachTurn, "gx-compile::layout::nth"),
    (M::ActivatedSortIgnored, "gx-core::trigger::activated"),
    (M::ManaAbilityOfASortUnheard, "gx-core::trigger::activated"),
    (M::TappedForgetsASourceThatLeft, "gx-core::trigger::tapped"),
    (M::TappedThatMadeNone, "gx-core::trigger::tapped"),
    (
        M::ManaBeforeAChoiceForgotten,
        "gx-core::control::activate::stages",
    ),    (
        M::TapForManaIsAnActivationToo,
        "gx-core::trigger::activated",
    ),
    (
        M::ActivationForgetsASourceThatLeft,
        "gx-core::trigger::tapped",
    ),
    (
        M::ActivationOfTheTopAbilityAlone,
        "gx-core::trigger::tapped",
    ),
];
