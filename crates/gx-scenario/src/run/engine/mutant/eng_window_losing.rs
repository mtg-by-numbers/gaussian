// group: EngWindowLosing + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_window_losing`: the engine points for the answers a payment
//! window leaves out because nothing pays after them (CR 601.2g, 602.2b, 118.3; #6939, #6907, #6705).
//! Compiled in a debug build only.

group! {
    EngWindowLosing;
    /// The mana window lists a mana ability that uses up what the rest of the payment needs, though
    /// another answer pays (wrong, CR 601.2g, 118.3).
    PayWindowListsWhatLoses,
    /// The payment judge is not asked about an ability that gives up or taps a creature, as if that
    /// were never one whose mana is needed (wrong, CR 601.2g, 118.3).
    PayWindowObjectIsNoSource,
    /// A card the play's own cost discards at random is nothing it needs (CR 601.2h).
    OwnRandomDiscardTakesNothing,
    /// It lists one that takes the creature the play's own cost still needs, as soon as the pool pays
    /// the mana (wrong, CR 601.2h, 602.2b).
    PayWindowPoolIsTheWholeCost,
    /// It takes what a test of one source could not decide for harmless, and does not ask the judge:
    /// a source with two uses gives the wrong colour first (wrong, CR 601.2g).
    PayWindowUndecidedUseIsHarmless,
    /// It leaves an answer out also where it is not known that another one pays, and with it the
    /// way on (wrong, CR 601.2g).
    PayWindowInDoubtHides,
    /// Where a source adds one of several types, one type that loses the payment hides the others
    /// (wrong, CR 601.2g, 106.1b).
    PayWindowOneTypeLosesForAll,
    /// A card given up for mana is not counted as one delve can exile (wrong, CR 702.66a).
    PayWindowGivenUpCardPaysNothing,
    /// To be given up, a source of mana is taken to be as good as any permanent like it (wrong,
    /// CR 601.2g, 605.3a).
    PayWindowSourceIsLikeAnyOther,
    /// A mana ability that costs mana loses the payment while the pool is empty, though another one
    /// can be activated to pay for it (wrong, CR 602.2b, 605.3a).
    ManaCostFromThePoolAlone,
    /// The mana window and the pick list offer a creature to be tapped for convoke whose own mana the
    /// rest needs (wrong, CR 601.2g, 702.51a).
    ConvokePickUnjudged,
    /// They offer a card to be exiled for delve that the cost of a source of mana needs (wrong, CR
    /// 601.2g, 702.66a).
    DelvePickUnjudged,
    /// Delve may exile as many cards as there is generic mana, though a cost needs one of them
    /// (wrong, CR 601.2g, 702.66a).
    DelveLeavesNone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PayWindowListsWhatLoses, "pay-window-lists-what-loses"),
    (M::PayWindowObjectIsNoSource, "pay-window-object-is-no-source"),
    (M::OwnRandomDiscardTakesNothing, "own-random-discard-takes-nothing"),
    (M::PayWindowPoolIsTheWholeCost, "pay-window-pool-is-the-whole-cost"),
    (M::PayWindowUndecidedUseIsHarmless, "pay-window-undecided-use-is-harmless"),
    (M::PayWindowInDoubtHides, "pay-window-in-doubt-hides"),
    (M::PayWindowOneTypeLosesForAll, "pay-window-one-type-loses-for-all"),
    (M::PayWindowGivenUpCardPaysNothing, "pay-window-given-up-card-pays-nothing"),
    (M::PayWindowSourceIsLikeAnyOther, "pay-window-source-is-like-any-other"),
    (M::ManaCostFromThePoolAlone, "pay-window-mana-cost-from-the-pool-alone"),
    (M::ConvokePickUnjudged, "convoke-pick-unjudged"),
    (M::DelvePickUnjudged, "delve-pick-unjudged"),
    (M::DelveLeavesNone, "delve-leaves-none"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PayWindowListsWhatLoses,
        &["601.2g", "602.2b", "702.51a"],
        &["a-creature-another-source-has-to-tap-is-not-offered-for-its-own-mana", "a-land-is-not-offered-to-give-up-the-creature-whose-mana-is-still-due", "a-real-creature-that-the-ability-itself-has-to-tap-is-not-tapped-for-its-mana", "the-only-mana-that-pays-is-not-offered-to-an-ability-that-costs-mana", "a-creature-that-has-to-convoke-is-not-offered-for-mana-of-another-colour"],
    ),
    (
        M::PayWindowObjectIsNoSource,
        &["601.2g"],
        &["a-real-creature-is-not-given-up-when-only-mana-for-creature-spells-is-left"],
    ),
    (
        M::OwnRandomDiscardTakesNothing,
        &["601.2g"],
        &["an-ability-that-discards-at-random-keeps-the-last-card-in-hand"],
    ),
    (
        M::PayWindowPoolIsTheWholeCost,
        &["602.2b"],
        &["a-creature-the-ability-has-to-give-up-is-not-given-up-for-mana-it-does-not-need"],
    ),
    (
        M::PayWindowUndecidedUseIsHarmless,
        &["601.2g"],
        &["a-creature-that-can-also-be-given-up-is-not-tapped-for-the-colour-that-loses"],
    ),
    (
        M::PayWindowInDoubtHides,
        &["601.2g"],
        &["an-artifact-is-offered-to-be-given-up-when-no-answer-finishes-the-payment"],
    ),
    (
        M::PayWindowOneTypeLosesForAll,
        &["601.2g"],
        &["an-artifact-that-taps-a-creature-for-one-of-two-colours-is-offered-for-the-one-that-pays"],
    ),
    (
        M::PayWindowGivenUpCardPaysNothing,
        &["702.66a"],
        &["a-creature-given-up-for-mana-is-offered-where-delve-then-exiles-it"],
    ),
    (
        M::PayWindowSourceIsLikeAnyOther,
        &["601.2g"],
        &["an-artifact-that-turns-one-mana-into-another-stays-while-a-plain-one-is-given-up"],
    ),
    (
        M::ManaCostFromThePoolAlone,
        &["605.3a"],
        &["a-mana-ability-that-costs-mana-is-offered-before-the-mana-that-pays-for-it", "an-ability-that-costs-two-mana-is-offered-before-the-two-sources-that-pay-for-it"],
    ),
    (
        M::ConvokePickUnjudged,
        &["601.2g", "702.51a"],
        &["a-spell-with-convoke-has-no-use-for-the-creature-whose-mana-it-needs", "a-creature-without-mana-convokes-while-the-one-whose-mana-is-needed-does-not"],
    ),
    (
        M::DelvePickUnjudged,
        &["702.66a"],
        &["a-spell-with-delve-leaves-the-card-that-a-source-of-mana-exiles", "a-spell-with-delve-takes-the-card-that-no-source-of-mana-needs"],
    ),
    (
        M::DelveLeavesNone,
        &["702.66a"],
        &["a-spell-with-delve-leaves-one-of-two-cards-for-a-source-of-mana"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PayWindowListsWhatLoses, "gx-core::control::question::after"),
    (M::PayWindowObjectIsNoSource, "gx-core::control::activate::potential::surely"),
    (M::OwnRandomDiscardTakesNothing, "gx-core::control::pay::plenty"),
    (M::PayWindowPoolIsTheWholeCost, "gx-core::control::pay::losing"),
    (M::PayWindowUndecidedUseIsHarmless, "gx-core::control::pay::losing"),
    (M::PayWindowInDoubtHides, "gx-core::control::question::after"),
    (M::PayWindowOneTypeLosesForAll, "gx-core::control::question::after"),
    (M::PayWindowGivenUpCardPaysNothing, "gx-core::control::question::used"),
    (M::PayWindowSourceIsLikeAnyOther, "gx-core::control::question::used"),
    (M::ManaCostFromThePoolAlone, "gx-core::control::question::after"),
    (M::ConvokePickUnjudged, "gx-core::control::cast::convoke::losing"),
    (M::DelvePickUnjudged, "gx-core::control::cast::delve::losing"),
    (M::DelveLeavesNone, "gx-core::control::cast::delve::losing"),
];
