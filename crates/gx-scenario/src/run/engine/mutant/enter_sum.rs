// group: EnterSum + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::enter_sum`: the wrong compile of an entry
//! counter amount that is the sum of two counts (CR 122.6, 614.1c). A variant
//! is a one-line wrong branch in `gx-compile` behind `toggle::on("name")`,
//! turned on while the scenario's `oracle` card table is built ([`toggle`]
//! names it).

group! {
    EnterSum;
    /// Only the first count is read: the permanents, not the graveyard cards
    /// (wrong, CR 122.6, 614.1c).
    FirstArmOnly,
    /// Only the second count is read: the graveyard cards, not the permanents
    /// (wrong, CR 122.6, 614.1c).
    SecondArmOnly,
}

/// No wrong compile is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const STEM: &str = "a-real-creature-enters-with-a-counter-for-each-zombie-you-control-and-zombie-card-in-your-graveyard";

/// Claim-scoped wrong compiles: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::FirstArmOnly, &["122.6"], &[STEM]),
    (M::SecondArmOnly, &["122.6"], &[STEM]),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FirstArmOnly, "gx-compile::enter"),
    (M::SecondArmOnly, "gx-compile::enter"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::FirstArmOnly => "enter-sum-first-arm",
        M::SecondArmOnly => "enter-sum-second-arm",
    }
}
