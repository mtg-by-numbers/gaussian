// group: EngFilterHelp + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_filter_help`: the engine points for what
//! a mana ability's own cost takes from the pool while a payment goes on (CR 601.2g,
//! 605.3a, 702.51a, 702.66a; #6953, #7122). Compiled in a debug build only.

group! {
    EngFilterHelp;
    /// What convoke or delve can still pay is not counted, so the ability's cost
    /// takes the mana the rest of the spell needs (wrong, CR 601.2g, 702.66a).
    FilterChoiceForgetsHelp,
    /// The count alone picks that mana, and one permanent counts for mana and for the
    /// play's own cost, so the payment is lost (wrong, CR 601.2g, 601.2h).
    FilterChoiceNotJudged,
    /// Mana after which the judge does not refuse the payment will do, so a mana ability turns
    /// {G} into {G} and nothing is nearer (wrong, CR 601.2g, 605.3a).
    FilterChoiceNotRefusedWillDo,
    /// The use of a once-each-turn ability that is about to be made is left for later, so its cost
    /// takes the mana only it could make again (wrong, CR 601.2g, 602.5b).
    JudgeForgetsTheUseInHand,
    /// The life that the ability's own cost takes is there for another cost (wrong, CR 119.4).
    JudgeForgetsTheLifeInHand,
    /// The life that the ability loses is there for another cost (wrong, CR 119.4).
    JudgeForgetsTheLossInHand,
    /// The creature that the ability's own cost taps still makes mana (wrong, CR 601.2g, 602.2b).
    JudgeForgetsTheObjectInHand,
    /// Of the creatures that the ability's own cost takes, only the first is given: the others
    /// still make mana (wrong, CR 601.2g, 602.2b).
    JudgeGivesOneObjectOfSeveral,
    /// Automatic payment activates no mana ability without a limit when there is a choice of mana
    /// to pay for it, and leaves the payment open (wrong, CR 601.2g, 605.3a).
    AutopayLeavesAChoiceOfMana,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FilterChoiceForgetsHelp, "filter-choice-forgets-help"),
    (M::FilterChoiceNotJudged, "filter-choice-not-judged"),
    (M::FilterChoiceNotRefusedWillDo, "filter-choice-not-refused-will-do"),
    (M::JudgeForgetsTheUseInHand, "judge-forgets-the-use-in-hand"),
    (M::JudgeForgetsTheLifeInHand, "judge-forgets-the-life-in-hand"),
    (M::JudgeForgetsTheLossInHand, "judge-forgets-the-loss-in-hand"),
    (M::JudgeForgetsTheObjectInHand, "judge-forgets-the-object-in-hand"),
    (M::JudgeGivesOneObjectOfSeveral, "judge-gives-one-object-of-several"),
    (M::AutopayLeavesAChoiceOfMana, "autopay-leaves-a-choice-of-mana"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FilterChoiceForgetsHelp,
        &["601.2g", "702.66a"],
        &["an-ability-that-also-costs-a-card-leaves-the-mana-delve-does-not-pay"],
    ),
    (
        M::FilterChoiceNotJudged,
        &["601.2g"],
        &[
            "a-mana-ability-s-cost-leaves-the-mana-a-spell-needs-while-the-creature-it-sacrifices-could-make-mana",
            "a-mana-ability-s-cost-leaves-the-mana-an-ability-needs-while-the-creature-it-sacrifices-could-make-mana",
            "two-mana-of-one-kind-pay-a-mana-ability-while-the-creature-given-up-could-make-mana",
            "a-mana-ability-turns-the-mana-the-spell-does-not-need-until-the-spell-is-paid",
            "a-mana-ability-that-gives-up-another-creature-leaves-the-mana-that-creature-could-make",
            "a-mana-ability-that-gives-up-two-creatures-leaves-the-mana-the-second-could-make",
        ],
    ),
    (
        M::JudgeForgetsTheUseInHand,
        &["601.2g", "602.5b"],
        &["a-mana-ability-of-once-each-turn-leaves-the-mana-it-cannot-make-again"],
    ),
    (
        M::JudgeForgetsTheLifeInHand,
        &["601.2g", "119.4"],
        &["a-mana-ability-that-costs-life-leaves-the-mana-no-life-is-left-to-make"],
    ),
    (
        M::JudgeForgetsTheLossInHand,
        &["601.2g", "119.4"],
        &["a-mana-ability-that-loses-life-leaves-the-mana-no-life-is-left-to-make"],
    ),
    (
        M::JudgeForgetsTheObjectInHand,
        &["601.2g", "602.2b"],
        &["a-mana-ability-that-taps-a-creature-leaves-the-mana-that-creature-could-make"],
    ),
    (
        M::JudgeGivesOneObjectOfSeveral,
        &["601.2g", "602.2b"],
        &["a-mana-ability-that-taps-two-creatures-leaves-the-mana-the-second-could-make"],
    ),
    (
        M::FilterChoiceNotRefusedWillDo,
        &["601.2g", "605.3a"],
        &["a-mana-ability-turns-the-mana-the-spell-does-not-need-until-the-spell-is-paid"],
    ),
    (
        M::AutopayLeavesAChoiceOfMana,
        &["601.2g", "605.3a"],
        &["automatic-payment-turns-the-mana-that-the-spell-does-not-need"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FilterChoiceForgetsHelp, "gx-core::control::activate::filter"),
    (M::FilterChoiceNotJudged, "gx-core::control::activate::filter::judged"),
    (M::FilterChoiceNotRefusedWillDo, "gx-core::control::activate::filter::judged"),
    (M::JudgeForgetsTheUseInHand, "gx-core::control::question::used"),
    (M::JudgeForgetsTheLifeInHand, "gx-core::control::question::used"),
    (M::JudgeForgetsTheLossInHand, "gx-core::control::question::used"),
    (M::JudgeForgetsTheObjectInHand, "gx-core::control::question::used"),
    (M::JudgeGivesOneObjectOfSeveral, "gx-core::control::question::used"),
    (M::AutopayLeavesAChoiceOfMana, "gx-core::control::activate::filter::judged"),
];
