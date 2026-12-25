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
];
