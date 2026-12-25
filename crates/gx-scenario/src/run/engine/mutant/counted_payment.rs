// group: CountedPayment + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::counted_payment`: the wrong compiles of a mana payment
//! made as something resolves whose amount is counted then (CR 118.12a, 107.1b); debug builds
//! only.

#![allow(clippy::enum_variant_names)]

group! {
    CountedPayment;
    /// The price is one whatever the count is (wrong, CR 118.12a).
    CountedPaymentIsOne,
    /// Two mana for each thing counted is one mana for each (wrong, CR 118.12a).
    CountedPaymentOneForEach,
    /// The fixed mana beside the counted part is not asked for (wrong, CR 118.12a).
    CountedPaymentDropsFixed,
    /// A count below zero is no price of zero (wrong, CR 118.12a, 107.1b).
    CountedPaymentBelowZero,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::CountedPaymentIsOne => "counted-payment-is-one",
        M::CountedPaymentOneForEach => "counted-payment-one-for-each",
        M::CountedPaymentDropsFixed => "counted-payment-drops-fixed",
        M::CountedPaymentBelowZero => "counted-payment-below-zero",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CountedPaymentIsOne,
        &["118.12a"],
        &[
            "a-real-counted-price-is-counted-as-it-is-paid",
            "a-real-counted-price-of-zero-is-still-asked",
            "a-real-counted-price-out-of-reach-counters-the-spell",
            "a-real-counted-price-reads-the-sacrificed-source-as-it-last-was",
            "a-real-counted-price-is-asked-of-the-player-who-cast",
            "a-real-counted-upkeep-price-counts-the-counter-just-put",
        ],
    ),
    (
        M::CountedPaymentOneForEach,
        &["118.12a"],
        &["a-real-price-of-two-for-each-is-paid-twice-over"],
    ),
    (
        M::CountedPaymentDropsFixed,
        &["118.12a"],
        &["a-real-fixed-price-joins-the-counted-one"],
    ),
    (
        M::CountedPaymentBelowZero,
        &["118.12a"],
        &["a-real-price-of-a-power-below-zero-is-zero"],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CountedPaymentIsOne, "gx-compile::routine::pay"),
    (M::CountedPaymentOneForEach, "gx-compile::routine::pay"),
    (M::CountedPaymentDropsFixed, "gx-compile::routine::pay"),
    (M::CountedPaymentBelowZero, "gx-compile::routine::pay"),
];
