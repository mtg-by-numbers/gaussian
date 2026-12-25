// group: FirstWilling + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::first_willing`: the wrong compiles of a payment that any
//! one of several players may make (CR 101.4, 118.12), each a branch behind
//! `toggle::on("name")` ([`toggle`] names it).

group! {
    FirstWilling;
    /// The players after the one who paid are asked too, and the last answer counts (wrong,
    /// CR 118.12).
    FirstWillingAsksOn,
    /// Only the first player in turn order is asked (wrong, CR 101.4).
    FirstWillingAsksOne,
}

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FirstWillingAsksOn,
        &["118.12"],
        &["a-real-ability-any-player-may-pay-against-stops-asking-once-one-has-paid"],
    ),
    (
        M::FirstWillingAsksOne,
        &["101.4"],
        &["a-real-ability-any-player-may-pay-against-stops-asking-once-one-has-paid"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FirstWillingAsksOn, "gx-compile::routine::pay_first"),
    (M::FirstWillingAsksOne, "gx-compile::routine::pay_first"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::FirstWillingAsksOn => "first-willing-asks-on",
        M::FirstWillingAsksOne => "first-willing-asks-one",
    }
}
