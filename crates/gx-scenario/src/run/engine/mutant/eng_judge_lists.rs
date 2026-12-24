// group: EngJudgeLists + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_judge_lists`: the engine points for the
//! mana abilities the payment judge adds to the mana window (CR 601.2g, 601.2h, 602.2b, 508.1i;
//! #6704). Compiled in a debug build only.

group! {
    EngJudgeLists;
    /// The mana window hides a source every way to pay needs, because one walk counts it as
    /// needed elsewhere (wrong, CR 601.2g, 601.2h, 602.2b).
    PayWindowJudgeUnasked,
    /// The mana window offers to give a payment up that can still be made, because one walk does
    /// not find the mana (wrong, CR 601.2h, 734.1).
    PayWindowGivesUpUnasked,
    /// It does not offer to give a payment up that can be made only with a mana ability that costs
    /// mana, although the engine picks that mana and may pick what the rest needs (wrong,
    /// CR 601.2h, 734.1).
    PayWindowTrustsACostedPlan,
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
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PayWindowJudgeUnasked, "pay-window-judge-unasked"),
    (M::PayWindowGivesUpUnasked, "pay-window-gives-up-unasked"),
    (
        M::PayWindowTrustsACostedPlan,
        "pay-window-trusts-a-costed-plan",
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
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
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
        &["a-source-s-plain-mana-is-listed-beside-its-conditional-mana", "a-source-s-plain-mana-is-listed-when-a-convoked-creature-meets-the-other-ability-s-condition"],
    ),
    (
        M::JudgeKeptSourceIsUsed,
        &["601.2g", "702.51a"],
        &["a-creature-tapped-for-convoke-is-not-sacrificed-for-mana", "a-creature-that-convoke-tapped-is-not-sacrificed-for-a-mana-ability-inside-that-payment"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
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
];
