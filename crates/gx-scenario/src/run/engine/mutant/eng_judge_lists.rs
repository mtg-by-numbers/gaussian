// group: EngJudgeLists + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_judge_lists`: the engine points for the plays and
//! the mana abilities the payment judge adds to the lists (CR 601.2g, 601.2h, 602.2b, 508.1i;
//! #6704). Compiled in a debug build only.

group! {
    EngJudgeLists;
    /// A play one walk over the sources does not find the mana for is no play, though another
    /// choice of what each cost takes pays for it (wrong, CR 118.3, 601.2g, 602.2b, 508.1i).
    ListingJudgeUnasked,
    /// A play the judge has no answer for is offered, though nothing pays for it (wrong, CR
    /// 601.2h).
    ListingJudgeInDoubtLists,
    /// It is not asked for an ability that works from a hand or a graveyard, such as cycling, so one
    /// that another choice pays for is not offered (wrong, CR 602.2b, 601.2g).
    HandAbilityJudgeUnasked,
    /// It is not asked for a cast from the graveyard, with flashback or aftermath, so one
    /// that another choice pays for is not offered (wrong, CR 601.2g, 601.2h, 702.34a, 702.127a).
    YardCastJudgeUnasked,
    /// For such a cast a source that counts the cards of the graveyard is left out, so one that it
    /// pays for after a card is discarded for mana is not offered (wrong, CR 601.2g, 702.34a).
    YardCastJudgeCountLeftOut,
    /// A card that a mana ability puts into the graveyard stands in for the one that an ability's own
    /// cost exiles, its source, so that source is exiled for mana too (wrong, CR 118.3, 602.2b, 702.128a).
    JudgeFallenCardStandsIn,
    /// It is not asked where the search over the mana abilities that cost mana gave up, so an ability that
    /// three of them in a row pay for is not offered (wrong, CR 601.2g, 602.2b).
    CoupledSearchNoIsSure,
    /// A source whose cost lacks graveyard cards now is taken never to have them, though another
    /// source is given up first, so the judge is not asked (wrong, CR 601.2g, 701.61a).
    ListingUnreadySourceIsNeverReady,
    /// A cast that is begun goes the other way to pay it where one walk does not find the mana for
    /// its mana cost, though the listing offered it for that (wrong, CR 118.9, 601.2b).
    AnnouncedJudgeUnasked,
    /// A higher X is offered on the mana alone, though the spell also pays X life or X cards (CR
    /// 107.3a, 118.3, 119.4 broken).
    AnnouncedXOfOwnCostUnread,
    /// A higher X is offered though what its targets add to the cost is not told (CR 601.2f broken).
    AnnouncedTaxedTargetsUnread,
    /// A higher X is offered that the mana pays only without what its X targets add, where that is not
    /// told (CR 601.2c, 601.2f broken; #7049).
    AnnouncedXOfTargetsTold,
    /// A source that is tapped for mana and could then be sacrificed for more is counted for one of
    /// them, and nothing says that the count is short (CR 601.2g, 605.3a broken).
    ShortCountUnsaid,
    /// The judge is asked for a spell with `{X}` at X = 0, also where no target fits that X
    /// (CR 107.3a, 601.2c broken).
    ListingJudgeForNoX,
    /// The judge is asked for the full price of a spell that a target makes cheaper (CR 601.2f, 601.2g
    /// broken).
    ListingJudgeToldNoReduction,
    /// The first question of a listing may spend everything, and nothing is left for the next, so what
    /// is listed depends on the order of the cards (CR 601.2g broken).
    ListingJudgeFirstTakesAll,
    /// The creatures that could help to pay stand behind the mana abilities in the judge's question, not
    /// each beside its own, and it does not know the answer (CR 601.2g, 702.51a broken).
    ListingJudgeHelpLeftApart,
    /// The judge reads the board of a cast with the card still in the hand (CR 601.2a, 601.2g
    /// broken).
    ListingJudgeReadsInHand,
    /// It reads only what the cost of the spell itself takes so (CR 601.2a, 601.2g, 601.2h broken).
    ListingJudgeOwnCostInHand,
    ManaAbilityXNotAnnounced,
    ManaAbilityXIsAll,
    ManaAbilityXIsNone,
    AnnouncedXNotSearched,
    ListedXNotSearched,
    ManaAbilityXBetweenUnjudged,
    /// Mana abilities that cost the same share what may pay for them where there is no room to keep them apart, with
    /// restricted mana there too (wrong, CR 106.6).
    CostsShareALineBesideRestrictedMana,
    ManaPotentialDistinctUnread,
    /// CR 106.7, 700.5: mana that counts devotion is of no type.
    ManaPotentialDevotionUnread,
    /// CR 106.7, 119.1: mana that counts a life total is of no type.
    ManaPotentialLifeUnread,
    PayWindowListsWhatItPaysFor,
    ManaAbilityXTooSmall,
    /// The X of a mana ability is asked for with its mana already there (CR 602.2b, 605.3a).
    ManaAbilityXAsksForItsMana,
    ManaPickLoopEndsEarly,
    ManaPicksCountOne,
    /// The mana window hides a source every way to pay needs, because one walk counts it as
    /// needed elsewhere (wrong, CR 601.2g, 601.2h, 602.2b).
    PayWindowJudgeUnasked,
    /// The mana window offers to give a payment up that can still be made, because one walk does
    /// not find the mana (wrong, CR 601.2h, 734.1).
    PayWindowGivesUpUnasked,
    /// It does not offer to give a payment up that can be made only with a mana ability that nothing
    /// but mana limits, although the engine picks that mana and may pick what the rest needs, again
    /// and again (wrong, CR 601.2h, 734.1).
    PayWindowTrustsACostedPlan,
    /// It offers to give a payment up that can be made, because a mana ability of that payment costs
    /// mana beside its `{T}` (wrong, CR 601.2h, 734.1).
    PayWindowDoubtsEachCostedPlan,
    /// Where one type of mana an ability can add finishes the payment, the mana window lists the
    /// ability for every type (wrong, CR 601.2g, 106.1b).
    PayWindowAnyTypeWillDo,
    /// Where several types a source can add finish the payment, the mana window lists only the one
    /// of the judge's plan (wrong, CR 601.2g, 106.1b).
    PayWindowListsThePlansTypeAlone,
    /// What a mana ability gives up is offered also where nothing pays without it (wrong,
    /// CR 601.2g, 118.3).
    GiveUpPickUnjudged,
    /// It offers no mana ability of the source the play's own cost needs, also not one that
    /// leaves the source as it is (wrong, CR 601.2g, 601.2h, 602.2b).
    OwnSourceNeverHelps,
    /// Nothing is thought to leave for the cost that is being paid, once its own ability is off: what
    /// only that turns on is no way to pay (wrong, CR 601.2g, 611.3b).
    JudgeCostInHandUnread,
    /// While a mana ability's cost is being paid, the life that another could give is not thought of:
    /// what only that life pays is no way to pay (wrong, CR 601.2g, 120.3f, 119.4).
    JudgeLifeBesideACostUnread,
    /// What a cost gives up is gone, although an effect replaces the move and it stays (wrong,
    /// CR 118.11, 614.6).
    JudgeReplacedMoveIsGone,
    /// Where a source has a condition and something can leave for mana, nothing is known of the
    /// payment, not even what pays without that source (wrong, CR 601.2g, 602.5b, 702.51a).
    JudgeConditionRefusesTheQuestion,
    /// The mana window asks after an ability that one walk does not find a way for only where the
    /// judge's plan begins with its source, and hides it beside the source's other ability
    /// elsewhere (wrong, CR 601.2g, 605.3a).
    PayWindowAsksAboutOneSource,
    /// The mana window lists the own sacrifice of a creature that is tapped for convoke, because the
    /// rest could be paid after it (wrong, CR 601.2g, 601.2h, 702.51a).
    JudgeKeptSourceIsUsed,
    /// The judge is asked about each type of mana that the payment has no use for, runs out of work,
    /// and the mana window lists them though nothing pays after them (wrong, CR 601.2g, 601.2h).
    PayWindowAsksEachIdleType,
    /// The judge is not asked for a cast with escape, so one that a mana ability paid by another one
    /// makes payable is not offered (wrong, CR 601.2g, 702.138a).
    EscapeCastJudgeUnasked,
    /// It is not asked for a spell whose modes have costs of their own, so one that another choice pays
    /// for is not offered (wrong, CR 601.2g, 700.2h, 702.172a).
    ModeCostJudgeUnasked,
    /// Where the judge's search runs out of work, what is left to tap is not counted, and the window
    /// lists an answer that leaves too little (wrong, CR 601.2g).
    PaymentJudgeDoesNotCount,
    /// The judge is not told which permanent gives the others their mana ability, so the mana window
    /// lists that one's own sacrifice first, after which nothing pays (wrong, CR 601.2g, 605.3a).
    JudgeGiverUnknown,
    /// CR 302.6, 611.3b: wrong, a new creature keeps haste without what gives it.
    JudgeHasteOutlastsItsGiver,
    /// A mana ability with a condition is left out as soon as any cost gives something up, though what the
    /// condition counts stays, so a payable cast is not offered (wrong, CR 601.2g, 602.5b).
    JudgeConditionEndsWithAnyCost,
    /// The judge tries each way to use a land whose mana nothing here admits, runs out of work, and a
    /// payable cast is not offered (wrong, CR 106.6, 601.2g).
    JudgeTriesManaOfNoUse,
    /// CR 702.138a, 601.2g: wrong, a graveyard cast short of cards waits only for sources that give
    /// themselves up.
    EscapeShortCountEndsIt,
    /// CR 702.138a, 118.3: wrong, a source counts as a card to come though another cost taps it.
    EscapeCountsATappedSource,
    /// CR 601.2g, 602.2b: wrong, a craft or a forage, paid from two zones, is no cost the judge holds: its
    /// window lists what loses it.
    JudgeMixedCostUnread,
    /// CR 601.2g, 611.3b: wrong, what gives haste and something more is not given up before all else.
    JudgeMoreThanHasteInDoubt,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ListingJudgeUnasked, "listing-judge-unasked"),
    (M::ListingJudgeInDoubtLists, "listing-judge-in-doubt-lists"),
    (M::HandAbilityJudgeUnasked, "hand-ability-judge-unasked"),
    (M::YardCastJudgeUnasked, "yard-cast-judge-unasked"),
    (M::YardCastJudgeCountLeftOut, "yard-cast-judge-count-left-out"),
    (M::JudgeFallenCardStandsIn, "judge-fallen-card-stands-in"),
    (M::CoupledSearchNoIsSure, "coupled-search-no-is-sure"),
    (
        M::ListingUnreadySourceIsNeverReady,
        "listing-unready-source-is-never-ready",
    ),
    (M::AnnouncedJudgeUnasked, "announced-judge-unasked"),
    (M::AnnouncedXOfOwnCostUnread, "supposed-x-of-its-own-cost-unread"),
    (M::AnnouncedTaxedTargetsUnread, "announced-judge-taxed-targets-unread"),
    (M::AnnouncedXOfTargetsTold, "announced-judge-x-of-targets-taken-as-told"),
    (M::ShortCountUnsaid, "tap-then-sac-short-count-unsaid"),
    (M::ListingJudgeForNoX, "listing-judge-asked-for-no-x"),
    (M::ListingJudgeToldNoReduction, "listing-judge-told-no-target-reduction"),
    (M::ListingJudgeFirstTakesAll, "listing-judge-first-takes-all"),
    (M::ListingJudgeHelpLeftApart, "listing-judge-help-left-apart"),
    (M::ListingJudgeReadsInHand, "listing-judge-reads-in-hand"),
    (M::ListingJudgeOwnCostInHand, "listing-judge-own-cost-in-hand"),
    (M::ManaAbilityXNotAnnounced, "mana-ability-x-not-announced"),
    (M::ManaAbilityXIsAll, "mana-ability-x-is-all"),
    (M::ManaAbilityXIsNone, "mana-ability-x-is-none"),
    (M::AnnouncedXNotSearched, "announced-x-not-searched"),
    (M::ListedXNotSearched, "listed-x-not-searched"),
    (M::ManaAbilityXBetweenUnjudged, "mana-ability-x-between-unjudged"),
    (M::ManaPotentialDistinctUnread, "mana-potential-distinct-unread"),
    (M::ManaPotentialDevotionUnread, "mana-potential-devotion-unread"),
    (M::ManaPotentialLifeUnread, "mana-potential-life-unread"),
    (M::PayWindowListsWhatItPaysFor, "pay-window-lists-what-it-pays-for"),
    (M::ManaAbilityXTooSmall, "mana-ability-x-too-small-is-offered"),
    (M::ManaAbilityXAsksForItsMana, "mana-ability-x-asks-for-its-mana"),
    (M::ManaPickLoopEndsEarly, "mana-pick-loop-ends-early"),
    (M::ManaPicksCountOne, "mana-picks-count-one"),
    (M::PayWindowJudgeUnasked, "pay-window-judge-unasked"),
    (M::PayWindowGivesUpUnasked, "pay-window-gives-up-unasked"),
    (
        M::PayWindowTrustsACostedPlan,
        "pay-window-trusts-a-costed-plan",
    ),
    (
        M::PayWindowDoubtsEachCostedPlan,
        "pay-window-doubts-each-costed-plan",
    ),
    (M::PayWindowAnyTypeWillDo, "pay-window-any-type-will-do"),
    (
        M::PayWindowListsThePlansTypeAlone,
        "pay-window-lists-the-plans-type-alone",
    ),
    (M::GiveUpPickUnjudged, "give-up-pick-unjudged"),
    (M::OwnSourceNeverHelps, "own-source-never-helps"),
    (M::JudgeCostInHandUnread, "judge-cost-in-hand-unread"),
    (
        M::JudgeLifeBesideACostUnread,
        "judge-life-beside-a-cost-unread",
    ),
    (M::JudgeReplacedMoveIsGone, "judge-replaced-move-is-gone"),
    (M::JudgeConditionRefusesTheQuestion, "judge-condition-refuses-the-question"),
    (M::PayWindowAsksAboutOneSource, "pay-window-asks-about-one-source"),
    (M::JudgeKeptSourceIsUsed, "judge-kept-source-is-used"),
    (M::PayWindowAsksEachIdleType, "pay-window-asks-each-idle-type"),
    (M::EscapeCastJudgeUnasked, "escape-cast-judge-unasked"),
    (M::ModeCostJudgeUnasked, "mode-cost-judge-unasked"),
    (M::PaymentJudgeDoesNotCount, "payment-judge-does-not-count"),
    (M::JudgeGiverUnknown, "judge-giver-unknown"),
    (M::JudgeHasteOutlastsItsGiver, "judge-haste-outlasts-its-giver"),
    (M::JudgeConditionEndsWithAnyCost, "judge-condition-ends-with-any-cost"),
    (M::JudgeTriesManaOfNoUse, "judge-tries-mana-of-no-use"),
    (M::EscapeShortCountEndsIt, "escape-short-count-ends-it"),
    (M::EscapeCountsATappedSource, "escape-counts-a-tapped-source"),
    (M::JudgeMixedCostUnread, "judge-mixed-cost-unread"),
    (M::JudgeMoreThanHasteInDoubt, "judge-more-than-haste-in-doubt"),
    (M::CostsShareALineBesideRestrictedMana, "fees-share-beside-restricted-mana"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EscapeCountsATappedSource,
        &["702.138a"],
        &["an-escape-is-not-offered-where-the-creature-it-waits-for-is-tapped-for-its-mana"],
    ),
    (
        M::JudgeMixedCostUnread,
        &["601.2g"],
        &[
            "a-craft-window-does-not-offer-the-material-that-leaves-the-cost-unpayable",
            "a-craft-window-does-not-offer-one-of-two-materials-that-leaves-the-cost-unpayable",
            "a-forage-window-does-not-offer-the-ability-that-leaves-the-cost-unpayable",
        ],
    ),
    (
        M::JudgeMoreThanHasteInDoubt,
        &["601.2g"],
        &[
            "a-creature-that-gives-haste-and-more-is-given-up-first-where-all-are-given-up",
            "a-creature-that-gives-flying-and-haste-is-given-up-first-where-all-are-given-up",
            "a-creature-that-gives-size-and-haste-is-given-up-first-where-all-are-given-up",
        ],
    ),
    (
        M::EscapeShortCountEndsIt,
        &["601.2g", "702.138a"],
        &[
            "an-escape-short-of-cards-is-offered-where-a-creature-given-up-for-mana-is-the-last-one",
            "a-graveyard-cast-for-its-own-cost-counts-a-creature-given-up-for-mana-among-the-cards-it-exiles",
        ],
    ),
    (
        M::JudgeTriesManaOfNoUse,
        &["106.6", "601.2g"],
        &["an-escape-is-offered-beside-a-land-whose-mana-pays-for-creature-spells-alone"],
    ),
    (
        M::JudgeConditionEndsWithAnyCost,
        &["601.2g", "602.5b"],
        &["a-land-that-asks-for-an-artifact-pays-where-an-enchantment-is-given-up-for-mana"],
    ),
    (
        M::JudgeHasteOutlastsItsGiver,
        &["601.2g"],
        &[
            "a-creature-that-gives-haste-is-not-given-up-first-where-a-new-one-is-to-be-tapped-for-blue",
            "a-creature-that-gives-flying-and-haste-is-not-given-up-first-where-a-new-one-is-to-be-tapped-for-blue",
        ],
    ),
    (
        M::JudgeGiverUnknown,
        &["601.2g", "605.3a"],
        &[
            "the-creature-that-gives-another-its-sacrifice-for-mana-is-given-up-last",
            "the-creature-that-gives-another-its-sacrifice-for-mana-is-given-up-last-the-other-order",
            "no-creature-is-given-up-to-a-land-while-its-gift-of-mana-is-still-needed",
            "no-creature-is-given-up-to-a-land-while-its-gift-of-mana-is-still-needed-the-other-order",
        ],
    ),
    (
        M::HandAbilityJudgeUnasked,
        &["602.2b", "605.3a"],
        &["a-land-with-a-second-restricted-mana-ability-still-pays-a-filter-land"],
    ),
    (
        M::JudgeFallenCardStandsIn,
        &["702.128a"],
        &["an-embalm-that-only-its-own-card-exiled-for-mana-pays-is-not-offered"],
    ),
    (
        M::CoupledSearchNoIsSure,
        &["601.2g", "602.2b"],
        &[
            "an-ability-is-offered-that-four-mana-abilities-in-a-row-pay-for-the-last-one-oldest",
        ],
    ),
    (
        M::YardCastJudgeUnasked,
        &["601.2g", "702.34a", "702.127a"],
        &["a-flashback-cost-that-two-sources-pay-by-tapping-two-others-is-offered", "an-aftermath-half-is-offered-where-a-source-exiles-the-one-given-up", "a-retrace-cast-is-offered-where-a-creature-given-up-for-mana-is-exiled-for-the-rest", "a-jump-start-cast-is-offered-where-a-creature-given-up-for-mana-is-exiled-for-the-rest"],
    ),
    (
        M::YardCastJudgeCountLeftOut,
        &["601.2g", "702.34a"],
        &["a-flashback-cost-is-offered-where-a-card-discarded-for-mana-raises-what-another-source-adds"],
    ),
    (
        M::ListingJudgeUnasked,
        &["601.2g", "702.51a", "702.175a"],
        &[
            "two-creatures-that-tap-another-each-make-a-colour-beside-two-that-tap-for-one-colour",
            "a-delve-spell-is-paid-with-the-cards-its-own-mana-puts-in-the-graveyard",
            "a-spell-that-costs-a-creature-is-a-cast-when-another-is-tapped-and-then-given-up",
            "a-creature-with-a-tap-ability-for-mana-is-one-of-three-tapped-for-three",
            "an-artifact-is-tapped-for-mana-and-then-given-up-for-more",
            "a-creature-whose-mana-costs-a-discard-is-then-given-up-for-more",
            "a-creature-is-given-up-for-mana-beside-two-that-help-to-cast",
            "an-extra-cost-is-offered-when-a-forage-pays-for-it-with-a-card-given-up-first",
            "a-spell-that-two-sources-pay-by-tapping-two-others-is-offered",
            "five-sources-that-each-tap-a-creature-make-five-colours",
        ],
    ),
    (
        M::ListingJudgeInDoubtLists,
        &["601.2g", "605.3a"],
        &["a-spell-no-source-has-the-colour-for-stays-out-beside-a-source-that-costs-mana"],
    ),
    (
        M::ListingUnreadySourceIsNeverReady,
        &["701.61a"],
        &["a-forage-takes-a-card-given-up-for-the-mana-of-another-source"],
    ),
    (
        M::AnnouncedXOfOwnCostUnread,
        &["118.3"],
        &["an-x-is-not-offered-where-its-life-is-what-the-mana-costs"],
    ),
    (
        M::AnnouncedTaxedTargetsUnread,
        &["601.2f"],
        &["an-x-whose-last-target-costs-more-than-all-the-mana-is-not-offered"],
    ),
    (
        M::AnnouncedXOfTargetsTold,
        &["601.2f"],
        &["a-real-x-target-spell-offers-no-x-that-only-the-mana-without-the-added-cost-pays"],
    ),
    (
        M::AnnouncedJudgeUnasked,
        &["601.2g"],
        &["a-spell-with-another-cost-is-paid-by-the-mana-cost-only-one-choice-of-taps-makes", "a-value-of-x-only-one-choice-of-taps-pays-for-can-be-announced",
          "a-value-of-x-is-paid-by-one-choice-of-taps-at-the-price-its-target-gives-it", "a-kicker-is-paid-by-one-choice-of-taps-at-the-price-its-target-gives-the-spell"],
    ),
    (
        M::ListingJudgeToldNoReduction,
        &["601.2f"],
        &["a-spell-is-paid-by-one-choice-of-taps-at-the-price-its-target-gives-it"],
    ),
    (
        M::ListingJudgeFirstTakesAll,
        &["601.2g"],
        &["two-spells-that-each-need-the-same-choice-of-taps-are-both-casts-in-either-order"],
    ),
    (
        M::ListingJudgeHelpLeftApart,
        &["601.2g"],
        &["a-spell-with-convoke-is-a-cast-where-only-one-order-of-the-mana-abilities-pays"],
    ),
    (
        M::ListingJudgeForNoX,
        &["118.3"],
        &["a-spell-whose-target-needs-more-x-than-any-payment-is-not-offered"],
    ),
    (
        M::ListingJudgeReadsInHand,
        &["601.2g"],
        &["a-count-of-the-hand-is-read-without-the-spell-when-its-cost-taps-four-permanents"],
    ),
    (
        M::ListingJudgeOwnCostInHand,
        &["601.2g"],
        &[
            "a-creature-with-less-power-once-the-spell-has-left-the-hand-is-not-given-up-for-its-cost",
            "a-power-that-counts-the-hand-is-read-with-the-spell-on-the-stack-where-no-source-has-a-condition",
        ],
    ),
    (
        M::ShortCountUnsaid,
        &["601.2g"],
        &["red-from-a-filter-funded-by-an-untapped-land", "red-from-a-filter-funded-by-a-sacrificed-land"],
    ),
    (
        M::PayWindowJudgeUnasked,
        &["601.2g", "602.2b"],
        &["a-delve-spell-that-exiled-its-graveyard-card-first-still-gets-one-from-a-sacrificed-source", "an-artifact-pays-life-for-mana-while-its-own-tap-ability-is-paid-for"],
    ),
    (
        M::PayWindowGivesUpUnasked,
        &["601.2g", "601.2h", "508.1f"],
        &["a-delve-spell-that-exiled-its-graveyard-card-first-still-gets-one-from-a-sacrificed-source", "a-payment-that-can-be-finished-by-tapping-the-creature-to-be-sacrificed-is-not-given-up", "a-payment-that-one-more-tap-finishes-is-not-given-up-beside-a-source-that-costs-mana", "an-attack-cost-is-paid-by-creatures-tapped-together-beside-a-source-with-no-mana"],
    ),
    (
        M::PayWindowTrustsACostedPlan,
        &["601.2g", "602.2b"],
        &["a-payment-that-needs-one-mana-for-an-ability-and-keeps-another-can-be-given-up", "an-ability-whose-source-makes-the-mana-it-costs-with-mana-can-be-given-up"],
    ),
    (
        M::PayWindowDoubtsEachCostedPlan,
        &["601.2g", "601.2h"],
        &["a-spell-paid-through-an-altar-that-costs-mana-is-not-given-up", "a-payment-that-lost-its-mana-to-a-mana-ability-can-be-given-up"],
    ),
    (M::PayWindowAnyTypeWillDo, &["601.2g"], &["an-ability-that-costs-mana-is-listed-only-for-a-colour-that-pays"]),
    (
        M::PayWindowListsThePlansTypeAlone,
        &["601.2g"],
        &["a-source-given-up-for-one-of-two-colours-is-listed-for-each-colour-that-pays"],
    ),
    (
        M::GiveUpPickUnjudged,
        &["601.2g"],
        &["a-creature-whose-own-mana-is-still-needed-is-not-offered-to-be-given-up-for-mana"],
    ),
    (M::OwnSourceNeverHelps, &["602.2b"], &["an-artifact-pays-life-for-mana-while-its-own-tap-ability-is-paid-for"]),
    (
        M::JudgeCostInHandUnread,
        &["601.2g", "611.3b"],
        &["the-creature-that-changes-the-others-type-is-offered-to-be-given-up-for-mana", "the-creature-whose-static-ability-stops-a-mana-ability-is-offered-to-be-given-up-for-mana"],
    ),
    (
        M::JudgeLifeBesideACostUnread,
        &["601.2g", "120.3f"],
        &["the-creature-that-prevents-damage-is-offered-to-be-given-up-when-the-damage-then-gives-life"],
    ),
    (
        M::JudgeReplacedMoveIsGone,
        &["118.11", "614.6"],
        &["a-creature-that-stays-when-it-is-given-up-for-mana-is-offered-where-a-later-cost-needs-it"],
    ),
    (
        M::JudgeConditionRefusesTheQuestion,
        &["601.2g", "702.51a"],
        &["a-two-coloured-creature-that-convokes-pays-the-colour-no-other-source-surely-adds"],
    ),
    (
        M::PayWindowAsksAboutOneSource,
        &["601.2g"],
        &["a-source-s-plain-mana-is-listed-beside-mana-whose-condition-a-cost-could-end", "a-source-s-plain-mana-is-listed-when-a-convoked-creature-meets-the-other-ability-s-condition"],
    ),
    (
        M::JudgeKeptSourceIsUsed,
        &["601.2g", "702.51a"],
        &["a-creature-tapped-for-convoke-is-not-sacrificed-for-mana", "a-creature-that-convoke-tapped-is-not-sacrificed-for-a-mana-ability-inside-that-payment"],
    ),
    (M::PayWindowAsksEachIdleType, &["601.2g"], &["a-colour-of-no-use-is-not-listed-beside-a-source-that-costs-mana"]),
    (
        M::EscapeCastJudgeUnasked,
        &["601.2g", "702.138a"],
        &["an-escape-cost-is-offered-that-a-mana-ability-paid-by-another-one-feeds"],
    ),
    (
        M::ModeCostJudgeUnasked,
        &["601.2g", "702.172"],
        &["a-spree-spell-is-offered-that-a-forage-of-cards-given-up-for-mana-pays"],
    ),
    (M::ManaAbilityXNotAnnounced, &["605.3b"], &["a-real-land-adds-one-mana-for-each-of-the-counters-that-are-removed"]),
    (M::ManaAbilityXIsAll, &["601.2g"], &["a-real-creature-makes-two-colours-of-its-counters-one-after-the-other"]),
    (M::ManaAbilityXIsNone, &["601.2g"], &["a-real-land-with-more-counters-than-its-mana-is-asked-for-pays-a-dear-spell"]),
    (M::AnnouncedXNotSearched, &["601.2g"], &["a-real-spell-is-offered-each-x-that-a-lands-counters-pay", "a-real-spell-with-x-and-a-symbol-of-two-colours-is-offered-each-x-that-counters-pay", "a-real-spell-with-x-is-offered-the-one-more-that-life-for-its-symbol-leaves"]),
    (M::ListedXNotSearched, &["601.2g"], &["a-real-spell-with-x-and-a-colour-is-cast-with-a-lands-counters"]),
    (M::ManaAbilityXBetweenUnjudged, &["602.2b"], &["a-real-land-is-not-asked-for-more-counters-than-too-few"]),
    (M::ManaPotentialDistinctUnread, &["601.2g"], &["a-real-artifact-pays-five-colours-with-five-basic-land-types"]),
    (M::ManaPotentialDevotionUnread, &["106.7"], &["a-real-land-that-counts-devotion-could-produce-the-colour-of-a-symbol"]),
    (M::ManaPotentialLifeUnread, &["106.7"], &["a-real-land-that-counts-life-could-produce-any-colour"]),
    (M::PayWindowListsWhatItPaysFor, &["605.3c"], &["a-real-mana-ability-does-not-pay-for-itself"]),
    (M::ManaAbilityXAsksForItsMana, &["602.2b"], &["a-real-ability-asks-for-its-counters-before-its-mana-is-made"]),
    (M::ManaAbilityXTooSmall, &["601.2g"], &["a-real-spell-is-paid-for-in-the-window-with-the-counters-that-its-player-names"]),
    (M::ManaPickLoopEndsEarly, &["605.3b"], &["a-real-land-makes-each-mana-of-its-counters-of-either-of-two-colours"]),
    (M::ManaPicksCountOne, &["601.2g"], &["a-real-creature-that-counts-defenders-makes-as-many-mana-of-any-colours"]),
    (M::PaymentJudgeDoesNotCount, &["601.2g", "702.51a"], &["a-colour-of-no-use-is-not-listed-where-too-few-sources-are-left-for-the-rest", "a-source-that-taps-two-creatures-is-not-listed-where-each-is-needed-for-convoke"]),
    (M::CostsShareALineBesideRestrictedMana, &["106.6"], &["a-real-land-takes-no-mana-for-artifact-abilities-among-five-costs-of-mana-abilities"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ListingJudgeUnasked, "gx-core::control::question::ask"),
    (M::ListingJudgeInDoubtLists, "gx-core::control::question::ask"),
    (M::HandAbilityJudgeUnasked, "gx-core::control::activate::hand"),
    (M::YardCastJudgeUnasked, "gx-core::control::question::ask"),
    (M::YardCastJudgeCountLeftOut, "gx-core::control::question::ask"),
    (M::JudgeFallenCardStandsIn, "gx-core::control::question"),
    (M::CoupledSearchNoIsSure, "gx-core::mana"),
    (
        M::ListingUnreadySourceIsNeverReady,
        "gx-core::control::activate::costs",
    ),
    (M::ListingJudgeForNoX, "gx-core::control::cast::list_help"),
    (M::ListingJudgeToldNoReduction, "gx-core::control::cast::list_help"),
    (M::ListingJudgeFirstTakesAll, "gx-core::control::question::listing"),
    (M::ListingJudgeHelpLeftApart, "gx-core::control::question"),
    (M::ListingJudgeReadsInHand, "gx-core::control::question::listed"),
    (M::ListingJudgeOwnCostInHand, "gx-core::control::cast::question::listed"),
    (M::ManaPickLoopEndsEarly, "gx-core::control::activate::stages"),
    (M::ManaPicksCountOne, "gx-core::control::activate::potential::branch"),
    (M::ManaAbilityXTooSmall, "gx-core::control::activate::xcost"),
    (M::ManaAbilityXAsksForItsMana, "gx-core::control::activate::xcost"),
    (M::ManaAbilityXNotAnnounced, "gx-core::control::activate"),
    (M::ManaAbilityXIsAll, "gx-core::control::activate::rows::parts"),
    (M::ManaAbilityXIsNone, "gx-core::control::activate::rows::parts"),
    (M::AnnouncedXNotSearched, "gx-core::control::cast::announce"),
    (M::ListedXNotSearched, "gx-core::control::cast::list_help"),
    (M::ManaAbilityXBetweenUnjudged, "gx-core::control::question::packed::window"),
    (M::ManaPotentialDistinctUnread, "gx-core::control::activate::potential::branch::cond"),
    (M::ManaPotentialDevotionUnread, "gx-core::control::activate::potential::branch::cond"),
    (M::ManaPotentialLifeUnread, "gx-core::control::activate::potential::branch::cond"),
    (M::PayWindowListsWhatItPaysFor, "gx-core::control::question::packed::window"),
    (M::AnnouncedJudgeUnasked, "gx-core::control::question::ask"),
    (M::AnnouncedXOfOwnCostUnread, "gx-core::control"),
    (M::AnnouncedTaxedTargetsUnread, "gx-core::control::cast::costmods"),
    (M::AnnouncedXOfTargetsTold, "gx-core::control::cast::costmods"),
    (
        M::ShortCountUnsaid,
        "gx-core::control::activate::potential::slot",
    ),
    (
        M::PayWindowJudgeUnasked,
        "gx-core::control::activate::sacrifice::judged",
    ),
    (
        M::PayWindowGivesUpUnasked,
        "gx-core::control::activate::sacrifice::judged",
    ),
    (
        M::PayWindowTrustsACostedPlan,
        "gx-core::control::activate::sacrifice::judged",
    ),
    (
        M::PayWindowDoubtsEachCostedPlan,
        "gx-core::control::activate::sacrifice::judged",
    ),
    (
        M::PayWindowAnyTypeWillDo,
        "gx-core::control::activate::sacrifice::judged",
    ),
    (
        M::PayWindowListsThePlansTypeAlone,
        "gx-core::control::activate::sacrifice::judged",
    ),
    (
        M::GiveUpPickUnjudged,
        "gx-core::control::activate::sacrifice::judged",
    ),
    (
        M::OwnSourceNeverHelps,
        "gx-core::control::activate::sacrifice::judged",
    ),
    (M::JudgeCostInHandUnread, "gx-core::control::question"),
    (M::JudgeLifeBesideACostUnread, "gx-core::control::question"),
    (M::JudgeReplacedMoveIsGone, "gx-core::control::question"),
    (
        M::JudgeConditionRefusesTheQuestion,
        "gx-core::control::question",
    ),
    (
        M::PayWindowAsksAboutOneSource,
        "gx-core::control::activate::sacrifice::judged",
    ),
    (M::JudgeKeptSourceIsUsed, "gx-core::control::question::used"),
    (M::PayWindowAsksEachIdleType, "gx-core::control::question::after"),
    (M::EscapeCastJudgeUnasked, "gx-core::control::cast::origin::escape"),
    (M::ModeCostJudgeUnasked, "gx-core::control::cast::list_help"),
    (M::PaymentJudgeDoesNotCount, "gx-core::judge::count"),
    (M::JudgeGiverUnknown, "gx-core::control::question::given"),
    (M::JudgeHasteOutlastsItsGiver, "gx-core::control::question::given"),
    (M::JudgeConditionEndsWithAnyCost, "gx-core::control::question::steady::on"),
    (M::JudgeTriesManaOfNoUse, "gx-core::judge::search::spare"),
    (
        M::EscapeShortCountEndsIt,
        "gx-core::control::cast::origin::escape",
    ),
    (M::EscapeCountsATappedSource, "gx-core::control::question::ask"),
    (M::JudgeMixedCostUnread, "gx-core::control::question::mixed"),
    (M::JudgeMoreThanHasteInDoubt, "gx-core::control::question::given"),
    (M::CostsShareALineBesideRestrictedMana, "gx-core::control::question::packed"),
];
