// group: EngJudgeAmounts + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_judge_amounts`: the engine points for the amounts and the
//! costs of mana abilities that the payment judge reads (CR 601.2g, 602.2b, 605.3a; #6245, #6406).
//! Compiled in a debug build only.

group! {
    EngJudgeAmounts;
    /// A mana ability that also sets up a trigger for later is taken to add an amount nobody knows,
    /// so what it pays for is hidden (wrong, CR 601.2g, 603.3, 603.12).
    JudgeLaterTriggerHidesTheMana,
    /// A mana ability whose amount depends on a condition is taken to add an amount nobody knows,
    /// not even the least of its two ways, so what that least pays for is hidden (wrong, CR 601.2g,
    /// 605.3b, 608.2c).
    JudgeLeastOfAConditionUnread,
    /// A mana ability that puts a counter on its source as its cost, without a tap, is taken to
    /// cost what nobody knows, so what it pays for is hidden (wrong, CR 118.3, 122.1, 601.2g,
    /// 602.5b).
    JudgeCounterCostUnread,
    /// The payment judge is asked about the mana cost of a spell and not about its alternative
    /// cost, so a spell that only this pays for is hidden (wrong, CR 118.9, 601.2g, 601.2h).
    JudgeAlternativeCostUnasked,
    /// A spell with {X} and a required additional cost is not asked about, so one that only another
    /// choice of payments pays for is hidden (wrong, CR 107.3a, 601.2b, 601.2g).
    ListingJudgeAskedForNoXWithARequiredCost,
    /// The X offered count what the spell sacrifices for its cost as mana for X too, so an X nobody
    /// can pay is offered (wrong, CR 107.3a, 118.3, 601.2h).
    XPaidByWhatTheCostTakes,
    /// A mana ability that adds two mana of different colours is taken to add an amount nobody
    /// knows, so what it pays for is hidden (wrong, CR 601.2g, 106.1b, 605.3b).
    JudgeDifferentColoursUnread,
    /// Two mana of different colours pay as two of one colour, and a spell nobody can pay for is
    /// listed (wrong, CR 601.2g, 106.1b).
    JudgeDifferentColoursCanBeOne,
    /// What a source of two mana of different colours adds is not known while its own mana cost is
    /// paid, so that cost takes the mana the spell needs, and the cast cannot be finished (wrong, CR
    /// 106.1b, 601.2g, 605.3a).
    JudgeColoursToComeUnread,
    /// The ways of a source of different colours share the work of one question with all the rest, so
    /// that a spell that can be paid without them is hidden (wrong, CR 601.2g, 605.3a).
    JudgeColoursInOneQuestion,
    /// What a source of different colours gives up is not left out of the least amounts, so none of
    /// its mana is held beside an amount with a condition, and a spell is hidden (wrong, CR 601.2g,
    /// 605.3b).
    JudgeColoursGivenUpUncounted,
    /// Taps to help that can pay nothing of the total are weighed beside sources of different colours,
    /// so that the payment stops with such a source not offered (wrong, CR 601.2g, 605.3a).
    JudgeIdleHelpWeighed,
    /// The search for the first way to pay a cast takes all the steps there are, so that the second way
    /// is not looked for and the cast is hidden (wrong, CR 601.2b, 601.2g).
    ListingJudgeFirstWayTakesAll,
    /// A source that gives itself up, and whose card then pays, is offered only where the plan of
    /// the payment judge begins with it (wrong, CR 601.2g, 605.3a).
    PayWindowBeginsWithTheFirstStep,
    /// A source that gives others their mana ability is offered to be sacrificed first, though the
    /// others need it (wrong, CR 601.2g, 611.3b).
    PayWindowEffectOutlivesItsSource,
    /// Whether a source can be sacrificed first is asked with a plan that may use it for another
    /// cost before, so it is hidden where the plan does (wrong, CR 118.3, 601.2g, 605.3a).
    PayWindowFirstSourceTakenBefore,
    /// What a card discarded for mana adds to a count of the graveyard is never read, so a spell that
    /// is paid that way is not offered (wrong, CR 601.2g, 605.3a, 608.2h).
    JudgeDiscardUncounted,
    /// Of several abilities that count the graveyard only the first is looked at for a discard, so the
    /// order of the permanents decides what is offered (wrong, CR 601.2g, 605.3a, 608.2h).
    JudgeDiscardFirstCount,
    /// Only the first card that is counted is tried, so the order of the hand decides what is offered
    /// (wrong, CR 601.2g, 605.3a, 608.2h).
    JudgeDiscardFirstCard,
    /// A discard is asked about though an effect puts the card elsewhere, so a card that never gets to
    /// the graveyard is counted there (wrong, CR 614.6, 702.35a).
    JudgeDiscardHeardOrReplaced,
    /// The spell is offered, and its payment does not offer the discard that pays for it (wrong, CR
    /// 601.2g, 605.3a).
    PayWindowDiscardUncounted,
    /// A spell with another cost is offered for a card discarded for mana, and once it is cast its
    /// mana cost is no longer among the ways to pay (wrong, CR 601.2b, 601.2g).
    AnnouncedDiscardUncounted,
    /// A source that counts the graveyard makes the question of the payment longer to answer, and what
    /// is then left open is hidden, though it was found without that source (wrong, CR 601.2g, 605.3a).
    PayWindowCountHidesAnAnswer,
    /// A mana ability whose amount is its source's power, or depends on what its controller has, is
    /// taken to add an amount nobody knows, so what it cannot pay for is offered (wrong, CR 601.2c,
    /// 601.2h, 608.2c).
    JudgeSizeUnread,
    /// The power a mana ability reads is taken to stay though a creature that lowers it is given up
    /// for mana, so what that pays for is hidden (wrong, CR 601.2g, 611.3b).
    JudgeSizeTakenToStay,
    /// A mana ability of a color that was not chosen is taken to add an amount nobody knows, so a
    /// spell nobody can pay for is offered (wrong, CR 106.5, 601.2h).
    JudgeTypeNotChosenUnread,
    /// A mana ability that adds three types of mana is taken to add an amount nobody knows, so what it
    /// cannot pay for is offered (wrong, CR 106.1, 601.2c, 601.2h).
    JudgeThirdTypeUnread,
    /// Whatever is given up for mana is taken to change every count, so what a count that stays cannot
    /// pay for is offered (wrong, CR 601.2c, 601.2h, 608.2h).
    JudgeCountInDoubt,
    /// What is discarded for mana can raise the count of a graveyard by any number, so a target that
    /// no payment pays for is offered (wrong, CR 601.2c, 601.2h, 608.2h; #7049).
    JudgeMostOfACountUnread,
    /// The most that a count of a graveyard can add is what it adds now, so a target is left out that
    /// a card discarded for mana pays for (wrong, CR 601.2g, 608.2h; #7049).
    JudgeMostOfACountIsNow,
    /// A mana ability that also puts a counter on its source is taken to add an amount nobody knows,
    /// so a spell it cannot pay for is offered (wrong, CR 601.2h, 605.3b; #7049).
    JudgeCounterHidesTheMana,
    /// A counter that a mana ability puts on its own source could change what a condition of another
    /// object reads, so a spell that no payment pays for is offered (wrong, CR 122.1, 601.2h, 611.3a;
    /// #7049).
    JudgeCounterFeltElsewhere,
    /// An effect of a permanent on that permanent alone could change another one as it leaves, so a creature
    /// is offered for a cost though the payment is lost with it (wrong, CR 601.2g, 611.3b; #7780).
    JudgeOwnEffectFeltByOthers,
    /// A counter that a cost removes from one object could change the count of those on another (wrong,
    /// CR 122.1, 601.2h; #7049).
    JudgeCountFeelsAnyCounter,
    /// What the lands could produce is in doubt once any permanent leaves or gets a counter (wrong,
    /// CR 106.7, 601.2h; #7049).
    JudgeLandsFeelEverything,
    /// What a cost gives up could end the condition of an object that stays and reads itself alone
    /// (wrong, CR 601.2h, 611.3a; #7049).
    JudgeWhatLeavesFeltElsewhere,
    /// A source that is sacrificed as its own mana ability resolves is counted for that mana and nothing is said of it,
    /// so another part of the cost takes it once more (wrong, CR 601.2h, 605.3b).
    SourceGoneWithItsManaUnsaid,
    /// A source with counters to spare is taken to be sacrificed as its mana ability resolves, as one without is
    /// (wrong, CR 601.2h, 605.3b).
    CountersToSpareEndTheSource,
    /// Of what a mana ability sacrifices only its cost is read, not its source that goes with the last counter: it is
    /// sacrificed for mana once more, and is no card to come into the graveyard (wrong, CR 605.3b, 701.21a).
    SourceThatEndsIsKept,
    /// The life that the one who pays loses could be any player's, so a condition on the life of an opponent is in
    /// doubt (wrong, CR 119.4, 611.3a).
    JudgeAnyLifeInDoubt,
    /// What a creature of another player gives itself could matter to any payment (wrong, CR 118.3, 611.3a).
    JudgeOthersOwnSizeInDoubt,
    /// The life that mana gives other players or takes from them changes no condition (wrong, CR 601.2g, 611.3a).
    JudgeLifeOfOthersUnfelt,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::JudgeLaterTriggerHidesTheMana, "judge-later-trigger-hides-the-mana"),
    (M::JudgeLeastOfAConditionUnread, "judge-least-of-a-condition-unread"),
    (M::JudgeCounterCostUnread, "judge-counter-cost-unread"),
    (M::JudgeAlternativeCostUnasked, "judge-alternative-cost-unasked"),
    (M::ListingJudgeAskedForNoXWithARequiredCost, "listing-judge-asked-for-no-x-with-a-required-cost"),
    (M::XPaidByWhatTheCostTakes, "x-paid-by-what-the-cost-takes"),
    (M::JudgeDifferentColoursUnread, "judge-different-colours-unread"),
    (M::JudgeDifferentColoursCanBeOne, "judge-different-colours-can-be-one"),
    (M::JudgeColoursToComeUnread, "judge-colours-to-come-unread"),
    (M::JudgeColoursInOneQuestion, "judge-colours-in-one-question"),
    (M::JudgeColoursGivenUpUncounted, "judge-colours-given-up-uncounted"),
    (M::JudgeIdleHelpWeighed, "judge-idle-help-weighed"),
    (M::ListingJudgeFirstWayTakesAll, "listing-judge-first-way-takes-all"),
    (M::PayWindowBeginsWithTheFirstStep, "pay-window-begins-with-the-first-step"),
    (M::PayWindowEffectOutlivesItsSource, "pay-window-effect-outlives-its-source"),
    (M::PayWindowFirstSourceTakenBefore, "pay-window-first-source-taken-before"),
    (M::JudgeDiscardUncounted, "judge-discard-uncounted"),
    (M::JudgeDiscardFirstCount, "judge-discard-first-count"),
    (M::JudgeDiscardFirstCard, "judge-discard-first-card"),
    (M::JudgeDiscardHeardOrReplaced, "judge-discard-heard-or-replaced"),
    (M::PayWindowDiscardUncounted, "pay-window-discard-uncounted"),
    (M::AnnouncedDiscardUncounted, "announced-discard-uncounted"),
    (M::PayWindowCountHidesAnAnswer, "pay-window-count-hides-an-answer"),
    (M::JudgeSizeUnread, "judge-size-unread"),
    (M::JudgeSizeTakenToStay, "judge-size-taken-to-stay"),
    (M::JudgeTypeNotChosenUnread, "judge-type-not-chosen-unread"),
    (M::JudgeThirdTypeUnread, "judge-third-type-unread"),
    (M::JudgeCountInDoubt, "judge-count-in-doubt"),
    (M::JudgeMostOfACountUnread, "judge-most-of-a-count-unread"),
    (M::JudgeMostOfACountIsNow, "judge-most-of-a-count-is-now"),
    (M::JudgeCounterHidesTheMana, "judge-counter-hides-the-mana"),
    (M::JudgeCounterFeltElsewhere, "judge-counter-felt-elsewhere"),
    (M::JudgeOwnEffectFeltByOthers, "judge-own-effect-felt-by-others"),
    (M::JudgeCountFeelsAnyCounter, "judge-count-feels-any-counter"),
    (M::JudgeLandsFeelEverything, "judge-lands-feel-everything"),
    (M::JudgeWhatLeavesFeltElsewhere, "judge-what-leaves-felt-elsewhere"),
    (M::SourceGoneWithItsManaUnsaid, "source-gone-with-its-mana-unsaid"),
    (M::CountersToSpareEndTheSource, "counters-to-spare-end-the-source"),
    (M::SourceThatEndsIsKept, "source-that-ends-is-kept"),
    (M::JudgeAnyLifeInDoubt, "judge-any-life-in-doubt"),
    (M::JudgeOthersOwnSizeInDoubt, "judge-others-own-size-in-doubt"),
    (M::JudgeLifeOfOthersUnfelt, "judge-life-of-others-unfelt"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::JudgeLaterTriggerHidesTheMana,
        &["601.2g"],
        &[
            "a-source-that-sets-off-a-trigger-when-it-adds-mana-pays-beside-another-use-of-it",
            "a-source-with-a-delayed-trigger-beside-its-mana-pays-with-a-creature-used-twice",
        ],
    ),
    (
        M::JudgeLeastOfAConditionUnread,
        &["601.2g"],
        &[
            "a-land-with-a-conditional-amount-pays-the-least-it-adds-beside-a-creature-used-twice",
        ],
    ),
    (
        M::JudgeCounterCostUnread,
        &["601.2g"],
        &[
            "a-creature-that-takes-a-counter-for-mana-is-then-tapped-for-more",
        ],
    ),
    (
        M::JudgeAlternativeCostUnasked,
        &["601.2g"],
        &[
            "an-artifact-gives-a-creature-up-for-mana-and-is-then-tapped-for-an-alternative-cost",
        ],
    ),
    (
        M::ListingJudgeAskedForNoXWithARequiredCost,
        &["601.2g"],
        &[
            "a-spell-with-x-and-a-required-sacrifice-is-cast-for-any-x-that-pays",
        ],
    ),
    (
        M::XPaidByWhatTheCostTakes,
        &["118.3"],
        &[
            "a-price-that-falls-with-x-leaves-a-gap-in-what-a-required-sacrifice-lets-its-caster-choose",
            "an-x-that-only-the-artifact-of-the-cost-could-pay-is-not-offered",
        ],
    ),
    (
        M::JudgeDifferentColoursUnread,
        &["601.2g"],
        &[
            "a-source-of-two-mana-of-different-colours-pays-for-any-two-of-them-and-for-none-twice",
            "a-source-of-two-mana-of-different-colours-still-pays-once-the-lands-are-tapped",
            "a-source-of-different-colours-pays-for-a-spell-whose-cost-could-take-an-artifact-others-are-ruled-by",
            "restricted-mana-of-two-different-colours-pays-only-for-what-it-may-be-spent-on",
        ],
    ),
    (
        M::JudgeDifferentColoursCanBeOne,
        &["601.2g"],
        &[
            "a-source-of-two-mana-of-different-colours-pays-for-any-two-of-them-and-for-none-twice",
        ],
    ),
    (
        M::JudgeColoursToComeUnread,
        &["601.2g"],
        &[
            "a-source-of-two-different-colours-is-paid-for-with-the-mana-that-the-spell-cannot-use",
            "restricted-mana-pays-for-a-source-of-two-different-colours-and-the-rest-for-the-spell",
        ],
    ),
    (
        M::ListingJudgeFirstWayTakesAll,
        &["601.2g"],
        &["a-spell-stays-castable-by-its-second-price-when-the-search-for-the-first-one-runs-out"],
    ),
    (
        M::JudgeIdleHelpWeighed,
        &["601.2g"],
        &["sources-of-different-colours-pay-beside-artifacts-whose-improvise-has-nothing-to-pay"],
    ),
    (
        M::JudgeColoursInOneQuestion,
        &["601.2g"],
        &["a-spell-stays-listed-beside-two-sources-of-different-colours-and-a-full-hand"],
    ),
    (
        M::JudgeColoursGivenUpUncounted,
        &["601.2g"],
        &["a-source-of-different-colours-that-is-given-up-pays-beside-one-whose-amount-has-a-condition"],
    ),
    (
        M::PayWindowBeginsWithTheFirstStep,
        &["601.2g"],
        &[
            "a-creature-whose-card-is-needed-in-the-graveyard-can-be-sacrificed-for-mana-first",
        ],
    ),
    (
        M::PayWindowEffectOutlivesItsSource,
        &["601.2g"],
        &[
            "a-creature-that-gives-a-sacrifice-for-mana-is-not-given-up-first-where-a-forage-takes-both-cards",
            "a-creature-whose-type-lets-another-be-tapped-is-not-given-up-first-where-blue-is-needed",
        ],
    ),
    (
        M::PayWindowFirstSourceTakenBefore,
        &["601.2g"],
        &[
            "a-creature-can-be-sacrificed-first-though-another-source-could-tap-it-before",
        ],
    ),
    (
        M::JudgeDiscardFirstCount,
        &["601.2g"],
        &["a-card-discarded-for-mana-is-counted-by-the-second-of-two-sources-that-count"],
    ),
    (
        M::JudgeDiscardFirstCard,
        &["601.2g"],
        &["a-card-discarded-for-mana-is-counted-though-the-first-in-the-hand-counts-for-one-source-less"],
    ),
    (
        M::JudgeDiscardUncounted,
        &["601.2g"],
        &[
            "a-card-discarded-for-mana-is-counted-for-the-rest-of-the-payment",
        ],
    ),
    (
        M::JudgeDiscardHeardOrReplaced,
        &["601.2g"],
        &[
            "a-card-discarded-for-mana-and-exiled-instead-is-not-counted-in-the-graveyard",
            "a-card-that-exiles-itself-when-discarded-for-mana-is-not-counted-in-the-graveyard",
        ],
    ),
    (
        M::PayWindowDiscardUncounted,
        &["601.2g"],
        &[
            "a-card-discarded-for-mana-is-counted-for-the-rest-of-the-payment",
        ],
    ),
    (
        M::AnnouncedDiscardUncounted,
        &["601.2g"],
        &[
            "a-spell-with-another-cost-is-paid-with-a-card-discarded-for-mana-that-is-counted",
        ],
    ),
    (
        M::PayWindowCountHidesAnAnswer,
        &["601.2g"],
        &[
            "a-source-is-offered-for-each-colour-though-one-that-counts-the-graveyard-makes-the-payment-long",
        ],
    ),
    (
        M::JudgeSizeUnread,
        &["601.2f"],
        &[
            "a-target-that-adds-more-than-a-source-with-its-power-in-mana-pays-is-not-offered",
            "a-real-spell-is-not-castable-when-the-land-that-adds-more-with-two-others-stands-alone",
        ],
    ),
    (
        M::JudgeSizeTakenToStay,
        &["605.3b"],
        &[
            "a-mana-ability-that-wastes-mana-is-offered-beside-one-that-adds-more-once-a-creature-died",
        ],
    ),
    (
        M::JudgeTypeNotChosenUnread,
        &["601.2f"],
        &[
            "a-real-spell-is-not-castable-beside-a-copy-of-a-source-that-chose-no-color",
        ],
    ),
    (
        M::JudgeThirdTypeUnread,
        &["601.2f"],
        &[
            "a-target-that-adds-more-than-a-source-of-three-types-pays-is-not-offered",
        ],
    ),
    (
        M::JudgeCountInDoubt,
        &["601.2f"],
        &[
            "a-target-that-adds-too-much-beside-a-count-that-nothing-given-up-changes-is-not-offered",
        ],
    ),
    (
        M::JudgeMostOfACountUnread,
        &["601.2f"],
        &["a-real-target-is-not-offered-when-all-that-can-be-discarded-raises-a-count-too-little"],
    ),
    (
        M::JudgeMostOfACountIsNow,
        &["601.2f"],
        &["a-real-target-is-offered-when-what-is-discarded-raises-a-count-enough"],
    ),
    (
        M::JudgeCounterHidesTheMana,
        &["601.2f"],
        &["a-real-spell-is-not-castable-when-a-source-that-puts-a-counter-on-itself-makes-too-little"],
    ),
    (
        M::JudgeCounterFeltElsewhere,
        &["601.2f"],
        &["a-real-spell-is-not-castable-when-a-counter-moves-on-a-source-that-no-condition-reads"],
    ),
    (
        M::JudgeOwnEffectFeltByOthers,
        &["601.2g"],
        &["a-real-creature-is-not-given-up-beside-one-whose-effect-is-about-itself-alone"],
    ),
    (
        M::JudgeCountFeelsAnyCounter,
        &["601.2f"],
        &["a-real-spell-is-not-castable-when-a-counter-is-counted-beside-a-source-that-has-none-to-remove"],
    ),
    (
        M::JudgeLandsFeelEverything,
        &["601.2f"],
        &["a-real-spell-is-not-castable-when-what-is-given-up-is-no-land-and-the-lands-make-nothing"],
    ),
    (
        M::JudgeWhatLeavesFeltElsewhere,
        &["601.2f"],
        &["a-real-spell-is-not-castable-when-what-is-given-up-is-not-what-a-condition-reads"],
    ),
    (
        M::SourceGoneWithItsManaUnsaid,
        &["605.3b"],
        &["a-real-land-at-its-last-counter-is-a-card-for-an-ability-to-exile"],
    ),
    (
        M::CountersToSpareEndTheSource,
        &["605.3b"],
        &["a-real-land-with-a-counter-to-spare-pays-and-is-the-sacrifice-too", "a-real-land-with-a-counter-to-spare-is-sacrificed-for-more-mana"],
    ),
    (
        M::SourceThatEndsIsKept,
        &["605.3b"],
        &["a-real-land-at-its-last-counter-is-not-sacrificed-for-more-mana", "a-real-land-at-its-last-counter-is-a-card-to-escape-with", "a-real-land-at-its-last-counter-is-a-card-for-an-ability-to-exile", "a-real-land-at-its-last-counter-is-its-own-mana-or-an-altars", "a-real-land-that-gives-its-last-counter-for-mana-is-no-land-to-sacrifice", "five-real-lands-at-their-last-counter-are-no-mana-and-a-sacrifice-besides", "a-real-land-at-its-last-counter-is-gone-wherever-it-goes"],
    ),
    (
        M::JudgeAnyLifeInDoubt,
        &["118.3"],
        &["a-real-spell-in-life-is-not-offered-for-less-than-the-sum-where-its-player-has-a-creature-that-looks-at-the-life-of-opponents"],
    ),
    (
        M::JudgeOthersOwnSizeInDoubt,
        &["118.3"],
        &["a-real-spell-in-life-is-not-offered-for-less-than-the-sum-where-an-opponent-has-a-creature-that-looks-at-the-payers-life"],
    ),
    (
        M::JudgeLifeOfOthersUnfelt,
        &["601.2h"],
        &["a-real-cost-of-a-large-creature-is-not-paid-where-each-of-three-lands-for-its-mana-gives-an-opponent-the-life-that-ends-its-size", "a-real-cost-of-a-large-creature-is-not-paid-where-two-lands-together-give-an-opponent-the-life-that-ends-its-size"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::JudgeLaterTriggerHidesTheMana, "gx-core::control::activate::question"),
    (M::JudgeLeastOfAConditionUnread, "gx-core::control::activate::question"),
    (M::JudgeCounterCostUnread, "gx-core::control::activate::question"),
    (M::JudgeAlternativeCostUnasked, "gx-core::control::question::ask"),
    (M::ListingJudgeAskedForNoXWithARequiredCost, "gx-core::control::cast::required_cost"),
    (M::XPaidByWhatTheCostTakes, "gx-core::control::cast::announce"),
    (M::JudgeDifferentColoursUnread, "gx-core::control::activate::question::differ"),
    (M::JudgeDifferentColoursCanBeOne, "gx-core::control::activate::question::differ"),
    (M::JudgeColoursToComeUnread, "gx-core::control::activate::question"),
    (M::JudgeColoursInOneQuestion, "gx-core::control::activate::question"),
    (M::JudgeColoursGivenUpUncounted, "gx-core::control::activate::question"),
    (M::JudgeIdleHelpWeighed, "gx-core::control::question"),
    (M::ListingJudgeFirstWayTakesAll, "gx-core::control::question::listing"),
    (M::PayWindowBeginsWithTheFirstStep, "gx-core::control::question::act"),
    (M::PayWindowEffectOutlivesItsSource, "gx-core::control::question"),
    (M::PayWindowFirstSourceTakenBefore, "gx-core::control::question::ask"),
    (M::JudgeDiscardUncounted, "gx-core::control::activate::question::fall"),
    (M::JudgeDiscardFirstCount, "gx-core::control::activate::question::fall"),
    (M::JudgeDiscardFirstCard, "gx-core::control::activate::question::fall"),
    (M::JudgeDiscardHeardOrReplaced, "gx-core::control::activate::question::fall"),
    (M::PayWindowDiscardUncounted, "gx-core::control::activate::sacrifice::judged"),
    (M::AnnouncedDiscardUncounted, "gx-core::control::question::ask"),
    (M::PayWindowCountHidesAnAnswer, "gx-core::control::question"),
    (M::JudgeSizeUnread, "gx-core::control::activate::question"),
    (M::JudgeSizeTakenToStay, "gx-core::control::activate::question::counted"),
    (M::JudgeTypeNotChosenUnread, "gx-core::control::activate::question"),
    (M::JudgeThirdTypeUnread, "gx-core::control::activate::question"),
    (M::JudgeCountInDoubt, "gx-core::control::activate::question"),
    (M::JudgeMostOfACountUnread, "gx-core::control::activate::question::most"),
    (M::JudgeMostOfACountIsNow, "gx-core::control::activate::question::fall"),
    (M::JudgeCounterHidesTheMana, "gx-core::control::activate::question::after"),
    (M::JudgeCounterFeltElsewhere, "gx-core::control::question::steady::apart"),
    (M::JudgeOwnEffectFeltByOthers, "gx-core::control::question"),
    (M::JudgeCountFeelsAnyCounter, "gx-core::control::activate::question::counted"),
    (M::JudgeLandsFeelEverything, "gx-core::control::question::steady::apart"),
    (M::JudgeWhatLeavesFeltElsewhere, "gx-core::control::question::steady::apart"),
    (M::SourceGoneWithItsManaUnsaid, "gx-core::control::activate::potential::slot::scan"),
    (M::CountersToSpareEndTheSource, "gx-core::control::activate::question::after"),
    (M::SourceThatEndsIsKept, "gx-core::control::activate::question::after"),
    (M::JudgeAnyLifeInDoubt, "gx-core::control::question::steady"),
    (M::JudgeOthersOwnSizeInDoubt, "gx-core::control::question::steady"),
    (M::JudgeLifeOfOthersUnfelt, "gx-core::control::activate::rows"),
];
