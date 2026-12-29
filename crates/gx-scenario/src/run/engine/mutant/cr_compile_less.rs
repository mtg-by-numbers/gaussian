// group: CrCompileLess + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_less`: a wrong compile of a gain
//! of life that becomes a loss (CR 119.3, 614.1a), and of a number read of an object a cost took (CR 400.7j). Each variant is a one-line wrong branch behind
//! `toggle::on("name")` ([`toggle`] names it).

group! {
    CrCompileLess;
    /// Life that would be gained is lost: only the gain is dropped (wrong, CR 614.1a).
    GainBecomesNothing,
    /// What a filter compares with is 0, not the number of the object the cost took (wrong, CR 400.7j).
    PaidOperandIsNone,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GainBecomesNothing,
        &["614.1a"],
        &["a-real-enchantment-makes-an-opponents-life-gain-a-loss"],
    ),
    (
        M::PaidOperandIsNone,
        &["400.7j"],
        &[
            "a-real-wizard-counters-only-a-spell-of-the-discarded-cards-mana-value",
            "a-real-search-scries-only-after-a-dearer-sacrifice",
            "a-real-lesson-returns-a-creature-no-stronger-than-the-one-given-up",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GainBecomesNothing, "gx-compile::replace::less"),
    (M::PaidOperandIsNone, "gx-compile::routine::operand"),
];

/// The toggle name a wrong compile turns on in `gx_front::toggle` or `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::GainBecomesNothing => "gain-becomes-nothing",
        M::PaidOperandIsNone => "paid-operand-is-none",
    }
}
