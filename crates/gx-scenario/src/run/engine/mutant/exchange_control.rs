// group: ExchangeControl + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::exchange_control`: the wrong compiles of an exchange of
//! control of two permanents (CR 701.12b) and of a life total with a size (CR 701.12g); debug builds only.

group! {
    ExchangeControl;
    /// The two permanents stay with their controllers (wrong, CR 701.12b).
    ExchangeControlDropped,
    /// The life total changes and the creature keeps its size (wrong, CR 701.12g).
    LifeSizeKept,
    /// The size is set though the life total could not change (wrong, CR 701.12g).
    LifeSizeUnasked,
    /// The power takes part for the toughness and the toughness for the power (wrong, CR 701.12g).
    LifeSizeSwapped,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ExchangeControlDropped => "exchange-control-dropped",
        M::LifeSizeKept => "exchange-size-kept",
        M::LifeSizeUnasked => "exchange-size-unasked",
        M::LifeSizeSwapped => "exchange-size-swapped",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ExchangeControlDropped,
        &["701.12b"],
        &[
            "a-real-spell-exchanges-two-creatures-of-other-players",
            "a-real-creature-exchanges-itself-for-another",
        ],
    ),
    (
        M::LifeSizeKept,
        &["701.12g"],
        &[
            "a-real-legend-exchanges-your-life-with-its-power",
            "a-real-plant-exchanges-your-life-with-its-toughness",
        ],
    ),
    (
        M::LifeSizeUnasked,
        &["701.12g"],
        &["a-real-plant-exchanges-nothing-when-no-life-can-be-gained"],
    ),
    (
        M::LifeSizeSwapped,
        &["701.12g"],
        &[
            "a-real-plant-exchanges-your-life-with-its-toughness",
            "a-real-plant-exchanges-an-opponents-life-with-its-toughness",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ExchangeControlDropped, "gx-compile::routine::exchange"),
    (M::LifeSizeKept, "gx-compile::routine::exchange"),
    (M::LifeSizeUnasked, "gx-compile::routine::exchange"),
    (M::LifeSizeSwapped, "gx-compile::routine::exchange"),
];
