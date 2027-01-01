// group: Cr6xxOwnC + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_6xx_own_c`: a wrong engine of its own
//! for ids of CR 601 to 605 whose only kill the ledger credited to a neighbour
//! (#4806; one id per kill, #3507). Each variant turns on an engine point that
//! breaks the one rule and nothing else the scenario cites. Debug builds only.

group! {
    Cr6xxOwnC;
    /// A "tapped for mana" trigger hears every player's tap, not only the
    /// ones its seat relation names (wrong, CR 605.4, 603.2).
    ForManaTriggerAnySeat,
    /// An activation cost is paid from the active player's pool, not the
    /// activating player's (wrong, CR 602.1a).
    ActivationPaidByActive,
    /// An ordinary triggered ability is the active player's, whoever
    /// controlled its source when it triggered (wrong, CR 603.3a).
    TriggerControllerActive,
    /// After a mana ability, priority goes to the active player, not back to
    /// the one who activated it (wrong, CR 605.3, 602.2).
    ManaAbilityPriorityToActive,
    /// A "tapped for mana" trigger that adds mana for "its controller" adds it
    /// for the trigger's own controller, not the player who tapped (wrong,
    /// CR 106.12a, 605.4a).
    ForManaBonusToController,
    /// A "tapped for mana" trigger that chooses the type of its mana adds the first
    /// type, whatever the player chose (wrong, CR 106.1b, 605.4a).
    ForManaChoiceFirst,
    /// The mana potential leaves out the mana a "tapped for mana" trigger adds as a
    /// choice of type (wrong, CR 106.12a, 601.2g).
    ForManaChoiceUncounted,
    /// The mana potential leaves out what a "tapped for mana" trigger adds for a
    /// source whose own amount is counted (wrong, CR 605.4a, 601.2g).
    CountedTapHeardByNone,
    /// The mana potential lets a "tapped for mana" trigger hear a counted amount
    /// of none (wrong, CR 605.4a, 106.12a).
    CountedTapOfNoneHeard,
    /// One more mana "of any type that land produced" can be of any type (wrong, CR 106.12a).
    TappedTypeAny,
    /// A payment takes that mana to be of any type that the land could make, whichever it is tapped for (wrong,
    /// CR 106.12a, 601.2g).
    TappedTypeUntied,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ForManaTriggerAnySeat, "for-mana-trigger-any-seat"),
    (M::ActivationPaidByActive, "activation-paid-by-active"),
    (M::TriggerControllerActive, "trigger-controller-active"),
    (M::ManaAbilityPriorityToActive, "mana-ability-priority-to-active"),
    (M::ForManaBonusToController, "for-mana-bonus-to-controller"),
    (M::ForManaChoiceFirst, "for-mana-choice-first"),
    (M::ForManaChoiceUncounted, "for-mana-choice-uncounted"),
    (M::CountedTapHeardByNone, "counted-tap-heard-by-none"),
    (M::CountedTapOfNoneHeard, "counted-tap-of-none-heard"),
    (M::TappedTypeAny, "tapped-type-any"),
    (M::TappedTypeUntied, "tapped-type-untied"),
];

/// No point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: the one CR id and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TappedTypeAny,
        &["106.12"],
        &["a-real-enchantment-of-another-player-adds-for-whoever-taps"],
    ),
    (
        M::TappedTypeUntied,
        &["106.12"],
        &[
            "a-real-enchantment-adds-the-type-that-the-land-was-tapped-for",
            "two-real-enchantments-each-add-the-type-that-the-land-made",
        ],
    ),
    (
        M::ForManaTriggerAnySeat,
        &["605.4"],
        &[
            "tapping-for-colourless-adds-one-more",
            "a-land-its-controller-taps-for-mana-adds-one-more-for-them-alone",
        ],
    ),
    (
        M::ActivationPaidByActive,
        &["602.1a"],
        &["the-player-activating-pays-the-activation-cost"],
    ),
    (
        M::TriggerControllerActive,
        &["603.3a"],
        &["a-triggered-ability-is-controlled-by-its-sources-controller"],
    ),
    (
        M::ManaAbilityPriorityToActive,
        &["605.3"],
        &["a-mana-ability-leaves-priority-with-its-player"],
    ),
    (
        M::ForManaBonusToController,
        &["605.4"],
        &["a-real-global-tapped-for-mana-trigger-adds-for-the-tapper", "a-real-aura-on-a-land-adds-two-more-for-the-lands-controller"],
    ),
    (
        M::ForManaChoiceFirst,
        &["605.4"],
        &[
            "a-real-aura-adds-one-mana-of-any-colour-the-tapper-chooses",
            "a-real-aura-adds-two-mana-in-any-combination-one-choice-each",
        ],
    ),
    (
        M::ForManaChoiceUncounted,
        &["605.4"],
        &[
            "a-real-aura-adds-one-mana-of-any-colour-the-tapper-chooses",
            "a-real-aura-adds-two-mana-in-any-combination-one-choice-each",
        ],
    ),
    (
        M::CountedTapHeardByNone,
        &["605.4a"],
        &[
            "a-real-counted-source-with-an-extra-mana-trigger-pays-for-a-spell",
            "a-real-counted-source-gets-one-extra-mana-however-much-it-makes",
            "a-real-land-that-counts-creatures-gets-the-mana-of-its-aura",
        ],
    ),
    (
        M::CountedTapOfNoneHeard,
        &["605.4a"],
        &["a-real-counted-source-that-makes-no-mana-triggers-no-extra-mana"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ForManaTriggerAnySeat, "gx-core::control::activate::mana_trigger"),
    (M::ActivationPaidByActive, "gx-core::control::activate"),
    (M::TriggerControllerActive, "gx-core::trigger"),
    (M::ManaAbilityPriorityToActive, "gx-core::control::activate"),
    (M::ForManaBonusToController, "gx-core::control::activate::mana_trigger"),
    (M::ForManaChoiceFirst, "gx-core::control::activate::mana_trigger"),
    (M::ForManaChoiceUncounted, "gx-core::control::activate::potential"),
    (M::CountedTapHeardByNone, "gx-core::control::activate::potential"),
    (M::CountedTapOfNoneHeard, "gx-core::control::activate::potential"),
    (M::TappedTypeAny, "gx-core::control::activate::mana_trigger"),
    (M::TappedTypeUntied, "gx-core::control::activate::potential"),
];
