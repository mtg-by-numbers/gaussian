// group: EngJudgeLifeGiven + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_judge_life_given`: the engine points for a mana ability that
//! gives life beside its mana, in a question to the payment judge (CR 119.3, 601.2g, 605.3b). Compiled
//! in a debug build only.

group! {
    EngJudgeLifeGiven;
    /// The payment judge does not know a mana ability that gives life, so a spell that needs its mana
    /// beside a source with two uses is hidden (wrong, CR 601.2g, 605.3b).
    JudgeLifeGivenHidesTheMana,
    /// The life that a mana ability gives could pay for nothing, so a payment that needs it is called
    /// impossible (wrong, CR 119.4, 601.2g).
    JudgeLifeGivenIsOfNoUse,
    /// Beside a mana ability that gives life nothing is told of what cannot be paid, though no cost
    /// takes life, so a target that costs too much is offered (wrong, CR 601.2f, 601.2h).
    HealingAlwaysInDoubt,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::JudgeLifeGivenHidesTheMana, "judge-life-given-hides-the-mana"),
    (M::JudgeLifeGivenIsOfNoUse, "judge-life-given-is-of-no-use"),
    (M::HealingAlwaysInDoubt, "judge-healing-in-doubt"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::JudgeLifeGivenHidesTheMana,
        &["601.2g", "605.3b"],
        &["a-real-spell-is-castable-when-a-source-that-gives-life-stands-beside-one-given-up-for-mana",
            "a-real-spell-is-castable-when-a-colour-is-picked-and-each-opponent-gains-life-beside-a-land-given-up"],
    ),
    (
        M::JudgeLifeGivenIsOfNoUse,
        &["601.2g", "119.4"],
        &["a-colour-stays-listed-while-a-mana-ability-that-gives-life-can-give-what-another-costs"],
    ),
    (
        M::HealingAlwaysInDoubt,
        &["601.2f", "601.2h"],
        &["a-taxed-target-is-not-offered-beside-a-source-that-gives-life-when-nothing-costs-life"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::JudgeLifeGivenHidesTheMana, "gx-core::control::activate::question::after"),
    (M::JudgeLifeGivenIsOfNoUse, "gx-core::control::activate::question::after"),
    (M::HealingAlwaysInDoubt, "gx-core::control::question::gain"),
];
