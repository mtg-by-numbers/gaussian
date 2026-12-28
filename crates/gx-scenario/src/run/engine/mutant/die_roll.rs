// group: DieRoll + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::die_roll`: the wrong compiles of one die
//! rolled for a number or a results table (CR 706.2, 706.3a, 706.3b, 706.4);
//! debug builds only.

#![allow(clippy::enum_variant_names)]

group! {
    DieRoll;
    /// A row's range stops one short of its last number (wrong, CR 706.3a).
    DieRangeMissesItsLast,
    /// A row's range has no last number, so later results take the earlier
    /// rows too (wrong, CR 706.3a).
    DieRangeHasNoEnd,
    /// What is added to the roll is left out of its result (wrong, CR 706.2).
    DieModifierLeftOut,
    /// A "when you do" after a roll does not know the result (wrong, CR 706.4).
    DieResultNotCarried,
    /// "The other result" of two dice is the chosen one (wrong, CR 706.4).
    ChosenDieReadTwice,
    /// Nobody chooses between two results: the first die is the chosen one (wrong, CR 608.2d).
    TwoDiceInTheOrderRolled,
    /// A player who rolled is not heard (wrong, CR 706.1).
    RollNotHeard,
}

/// The toggle each wrong compile turns on, in `gx_front` or `gx_compile`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::DieRangeMissesItsLast => "die-range-misses-its-last",
        M::DieRangeHasNoEnd => "die-range-has-no-end",
        M::DieModifierLeftOut => "die-modifier-left-out",
        M::DieResultNotCarried => "die-result-not-carried",
        M::ChosenDieReadTwice => "chosen-die-is-read-twice",
        M::TwoDiceInTheOrderRolled => "two-dice-in-the-order-rolled",
        M::RollNotHeard => "roll-not-heard",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DieRangeMissesItsLast,
        &["706.3a"],
        &["a-real-results-table-has-one-row-for-each-result"],
    ),
    (
        M::DieRangeHasNoEnd,
        &["706.3a"],
        &["a-real-results-table-has-one-row-for-each-result"],
    ),
    (
        M::DieModifierLeftOut,
        &["706.2"],
        &["a-real-roll-adds-the-mana-value-of-its-targets"],
    ),
    (
        M::DieResultNotCarried,
        &["603.3d"],
        &["a-real-roll-fires-when-you-do-with-its-result"],
    ),
    (M::ChosenDieReadTwice, &["706.3b"], &["a-real-sorcery-destroys-by-the-chosen-result-and-makes-tokens-by-the-other",]),
    (M::TwoDiceInTheOrderRolled, &["706.3b"], &["a-real-sorcery-gives-the-other-result-when-the-second-die-is-chosen", "a-real-sorcery-damages-by-one-result-and-makes-treasures-by-the-other"]),
    (
        M::RollNotHeard,
        &["603.2e", "608.2h", "706.6"],
        &[
            "a-real-roll-is-heard-once-by-the-player-who-rolled",
            "a-real-roll-of-an-opponent-is-heard-by-that-opponents-own-card",
            "a-real-roll-again-is-heard-as-a-second-roll",
            "a-real-card-hears-no-roll-that-is-ignored",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DieRangeMissesItsLast, "gx-front::lower"),
    (M::DieRangeHasNoEnd, "gx-front::lower"),
    (M::DieModifierLeftOut, "gx-front::lower"),
    (M::DieResultNotCarried, "gx-compile::routine"),
    (M::ChosenDieReadTwice, "gx-front::lower"),
    (M::TwoDiceInTheOrderRolled, "gx-front::lower"),
    (M::RollNotHeard, "gx-compile::routine"),
];
