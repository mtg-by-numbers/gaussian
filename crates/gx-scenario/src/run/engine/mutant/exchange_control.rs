// group: ExchangeControl + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::exchange_control`: the wrong compile of an exchange of
//! control of two permanents (CR 701.12b); debug builds only.

group! {
    ExchangeControl;
    /// The two permanents stay with their controllers (wrong, CR 701.12b).
    ExchangeControlDropped,
}

/// The compile toggle each wrong compile turns on.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::ExchangeControlDropped => "exchange-control-dropped",
    }
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong compile, its CR id and the scenario stems it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ExchangeControlDropped,
    &["701.12b"],
    &[
        "a-real-spell-exchanges-two-creatures-of-other-players",
        "a-real-creature-exchanges-itself-for-another",
    ],
)];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[(M::ExchangeControlDropped, "gx-compile::routine::exchange")];
