// group: PayConditions + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::pay_conditions`: wrong engines for the conditions that a
//! payment can change or cannot (CR 611.3a, 601.2g). Each engine point is a cold test, compiled in a
//! debug build only.

group! {
    PayConditions;
    /// A tap, or life paid for mana, is taken to change no condition: a source that it turns on is not
    /// counted, and a colour that is a way to pay is not listed (wrong, CR 601.2g, 611.3a).
    NoConditionChanges,
    /// Any condition is taken to change with a tap, so a spell that nothing pays for is offered
    /// (wrong, CR 601.2h, 611.3a).
    AnyConditionInDoubt,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::NoConditionChanges, "judge-no-condition-changes"),
    (M::AnyConditionInDoubt, "judge-any-condition-in-doubt"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::NoConditionChanges,
        &["601.2g", "611.3a"],
        &[
            "a-colour-stays-listed-while-a-tap-can-give-another-source-its-haste-back",
            "a-colour-stays-listed-while-life-paid-can-give-another-source-its-haste-back",
        ],
    ),
    (
        M::AnyConditionInDoubt,
        &["601.2f", "611.3a"],
        &[
            "a-real-spell-is-not-castable-when-only-a-taxed-creature-with-a-condition-on-permanents-is-there",
            "a-real-spell-is-not-castable-when-only-a-taxed-creature-with-a-condition-on-a-graveyard-is-there",
        ],
    ),
];

/// The module of each engine point.
pub const HOMES: &[(M, &str)] = &[
    (M::NoConditionChanges, "gx-core::control::question"),
    (M::AnyConditionInDoubt, "gx-core::control::question"),
];
