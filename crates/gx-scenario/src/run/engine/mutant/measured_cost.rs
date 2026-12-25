// group: MeasuredCost + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::measured_cost`: the wrong compile of a
//! reduction of more than one generic mana for each unit (CR 118.7a, 601.2f);
//! debug builds only.

group! {
    MeasuredCost;
    /// Each unit takes one generic mana off, whatever the card says (CR 118.7a).
    ReductionFactorDropped,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ReductionFactorDropped => "reduction-factor-dropped",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ReductionFactorDropped,
    &["118.7a"],
    &[
        "a-real-spell-costs-two-less-for-each-basic-land-type-you-control",
        "a-real-spell-costs-two-less-for-each-creature-card-in-your-graveyard",
    ],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::ReductionFactorDropped, "gx-compile::casting::measure")];
