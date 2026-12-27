// group: Cr702OwnC + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_702_own_c`: a wrong engine of its own
//! for ids whose only kill the ledger credited to a neighbour (#4806; one id
//! per kill, #3507). Each variant turns on a cold `gx_state::mutant::on` point
//! in `gx-core` or `gx-view` that breaks the one thing the id says and nothing
//! else the scenario cites. Compiled in a debug build only.

group! {
    Cr702OwnC;
    /// Flanking also weakens a blocker that has flanking (CR 702.25a).
    FlankingHitsFlankingBlocker,
    /// Horsemanship is read as shadow: a creature with it can block only a
    /// creature with it (CR 702.31b).
    HorsemanshipBlocksOnlyRiders,
    /// Fear is read as "black creatures only": an artifact creature that is
    /// not black may not block (CR 702.36b).
    FearBlackOnly,
    /// A spell with split second does not stop non-mana activations
    /// (CR 702.61a).
    SplitSecondCastsOnly,
    /// A spell with split second also stops mana abilities (CR 702.61b).
    SplitSecondWithholdsMana,
    /// Delve exiles from the next seat's graveyard, not the caster's
    /// (CR 702.66a).
    DelveFromNextGraveyard,
    /// Reinforce is not an ability of a card in a library or on the
    /// battlefield (CR 702.77b).
    ReinforceLostOutsideHandAndYard,
    /// Retrace's additional cost discards any card, not a land (CR 702.81a).
    RetraceDiscardsAnyCard,
    /// Exalted also hears the lone attacker of another player (CR 702.83a).
    ExaltedHearsEveryPlayer,
    /// Phasing also happens when the untap step is skipped (CR 702.26m).
    PhasingDespiteSkippedUntap,
    /// Hideaway exiles its card face up (CR 702.75a).
    HideawayExilesFaceUp,
    /// Cycling is offered only with an empty stack (CR 702.29a).
    CyclingNeedsEmptyStack,
    /// A spell with split second does not bind its own controller
    /// (CR 702.61a).
    SplitSecondSparesController,
    /// A player who gains control of a permanent with hideaway may not look
    /// at the card it exiled (CR 702.75a).
    HideawayNewControllerBlind,
    /// Flanking does not hear a creature that enters blocking (CR 509.3d, 702.25a).
    FlankingHearsDeclaredBlocksOnly,
    /// A creature tapped for enlist that has left gives no power (CR 608.2h, 702.154a).
    EnlistedGoneGivesNoPower,
    /// A power below 0 of the creature tapped for enlist lowers the attacker's power
    /// (wrong, CR 107.1b).
    EnlistPowerBelowZero,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FlankingHitsFlankingBlocker, "flanking-blocker-flanking-ignored"),
    (M::HorsemanshipBlocksOnlyRiders, "horsemanship-blocks-only-riders"),
    (M::FearBlackOnly, "fear-black-only"),
    (M::SplitSecondCastsOnly, "split-second-casts-only"),
    (M::SplitSecondWithholdsMana, "split-second-withholds-mana"),
    (M::DelveFromNextGraveyard, "delve-from-next-graveyard"),
    (
        M::ReinforceLostOutsideHandAndYard,
        "reinforce-lost-in-library-and-battlefield",
    ),
    (M::RetraceDiscardsAnyCard, "retrace-discards-any-card"),
    (M::ExaltedHearsEveryPlayer, "exalted-any-controller"),
    (M::PhasingDespiteSkippedUntap, "phasing-despite-skipped-untap"),
    (M::HideawayExilesFaceUp, "hideaway-exiles-face-up"),
    (M::CyclingNeedsEmptyStack, "cycling-needs-empty-stack"),
    (M::SplitSecondSparesController, "split-second-spares-controller"),
    (M::HideawayNewControllerBlind, "hideaway-new-controller-blind"),
    (M::FlankingHearsDeclaredBlocksOnly, "flanking-hears-declared-blocks-only"),
    (M::EnlistedGoneGivesNoPower, "enlisted-gone-gives-no-power"),
    (M::EnlistPowerBelowZero, "enlist-power-below-zero"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: the one CR id and the scenario stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FlankingHitsFlankingBlocker,
        &["702.25a"],
        &["flanking-weakens-non-flanking-blocker"],
    ),
    (
        M::FlankingHitsFlankingBlocker,
        &["702.25"],
        &["a-real-flanking-attacker-weakens-only-a-blocker-without-flanking"],
    ),
    (
        M::HorsemanshipBlocksOnlyRiders,
        &["702.31a"],
        &["horsemanship-twice-blocked-only-by-riders"],
    ),
    (
        M::HorsemanshipBlocksOnlyRiders,
        &["702.31b"],
        &["a-real-horsemanship-creature-may-block-a-creature-without-it"],
    ),
    (
        M::FearBlackOnly,
        &["702.36a"],
        &["a-real-fear-creature-is-blocked-by-an-artifact-creature-of-any-colour"],
    ),
    (
        M::SplitSecondCastsOnly,
        &["702.61a"],
        &["a-real-card-with-split-second-blocks-spells-and-activations"],
    ),
    (
        M::SplitSecondWithholdsMana,
        &["702.61b"],
        &["a-real-card-with-split-second-blocks-spells-and-activations"],
    ),
    (
        M::DelveFromNextGraveyard,
        &["702.66a"],
        &["delve-exiles-graveyard-cards-to-pay"],
    ),
    (
        M::DelveFromNextGraveyard,
        &["702.66"],
        &["a-real-delve-spell-exiles-the-casters-graveyard-cards"],
    ),
    (
        M::ReinforceLostOutsideHandAndYard,
        &["702.77b"],
        &["a-card-with-reinforce-is-counted-in-every-zone"],
    ),
    (
        M::RetraceDiscardsAnyCard,
        &["702.81a"],
        &["a-real-retrace-spell-casts-from-the-graveyard-by-discarding-a-land"],
    ),
    (
        M::ExaltedHearsEveryPlayer,
        &["702.83a"],
        &["a-real-exalted-hears-only-its-controllers-lone-attacker"],
    ),
    (
        M::PhasingDespiteSkippedUntap,
        &["702.26m"],
        &["a-real-phasing-creature-stays-in-when-its-untap-step-is-skipped"],
    ),
    (
        M::HideawayExilesFaceUp,
        &["702.75"],
        &["a-real-hideaway-land-exiles-its-card-face-down"],
    ),
    // The hand-written hideaway scenarios: the card exiled face up is the
    // edge of 702.75a, their first cite.
    (
        M::HideawayExilesFaceUp,
        &["702.75a"],
        &[
            "hideaway-plays-the-hidden-card",
            "hideaway-plays-a-hidden-land",
            "hideaway-link-dies-with-the-source",
        ],
    ),
    (
        M::CyclingNeedsEmptyStack,
        &["702.29a"],
        &["a-real-cycling-card-is-offered-with-a-spell-on-the-stack"],
    ),
    (
        M::SplitSecondSparesController,
        &["702.61"],
        &["a-real-split-second-spell-also-binds-its-own-controller"],
    ),
    (
        M::HideawayNewControllerBlind,
        &["702.75a"],
        &[
            "the-new-controller-may-look-at-the-hideaway-card",
            "a-card-hidden-after-the-control-change-is-shown-to-the-new-controller",
        ],
    ),
    (
        M::FlankingHearsDeclaredBlocksOnly,
        &["702.25a"],
        &[
            "a-token-that-enters-blocking-a-creature-with-flanking-is-weakened",
            "a-creature-with-flanking-put-onto-the-block-of-one-with-flanking-sets-nothing-off",
        ],
    ),
    (
        M::EnlistedGoneGivesNoPower,
        &["702.154a"],
        &["a-creature-tapped-for-enlist-that-left-still-gives-the-power-it-had"],
    ),
    (
        M::EnlistPowerBelowZero,
        &["702.154a"],
        &[
            "a-creature-tapped-for-enlist-with-power-below-zero-gives-nothing",
            "a-creature-tapped-for-enlist-that-left-with-power-below-zero-gives-nothing",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FlankingHitsFlankingBlocker, "gx-core::trigger"),
    (M::HorsemanshipBlocksOnlyRiders, "gx-compile::keyword"),
    (M::FearBlackOnly, "gx-compile::keyword"),
    (M::SplitSecondCastsOnly, "gx-front::lower::mech"),
    (M::SplitSecondWithholdsMana, "gx-front::lower::mech"),
    (M::DelveFromNextGraveyard, "gx-core::control::cast::delve"),
    (M::ReinforceLostOutsideHandAndYard, "gx-core::control::activate"),
    (M::RetraceDiscardsAnyCard, "gx-front::lower::mech"),
    (M::ExaltedHearsEveryPlayer, "gx-core::trigger"),
    (M::PhasingDespiteSkippedUntap, "gx-core::control::step"),
    (M::HideawayExilesFaceUp, "gx-core::exec"),
    (M::CyclingNeedsEmptyStack, "gx-core::control::activate"),
    (M::SplitSecondSparesController, "gx-core::control::priority"),
    (M::HideawayNewControllerBlind, "gx-core::control::follow"),
    (M::FlankingHearsDeclaredBlocksOnly, "gx-core::trigger"),
    (M::EnlistedGoneGivesNoPower, "gx-core::trigger"),
    (M::EnlistPowerBelowZero, "gx-core::trigger"),
];
