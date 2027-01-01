// group: CrCompileCountersEach + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::cr_compile_counters_each`: the wrong
//! compiles of "put counters on each, as many as its own number" (CR 122.1,
//! 608.2c), each a `toggle::on("name")` branch in
//! `gx-compile::routine::counters_each` ([`toggle`] names it), turned on while
//! the scenario's `oracle` card table is built.

group! {
    CrCompileCountersEach;
    /// Every target gets the number the first one has (wrong, CR 608.2c).
    CountersEachFirstNumber,
    /// Every object gets as many counters as its power, whatever the
    /// instruction names (wrong, CR 608.2c).
    CountersEachAsPower,
}

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CountersEachFirstNumber,
        &["105.2"],
        &["each-of-up-to-two-creatures-gets-counters-as-many-as-its-colours"],
    ),
    (
        M::CountersEachAsPower,
        &["122.1a", "208.4b"],
        &[
            "each-other-creature-you-control-gets-counters-as-many-as-its-toughness",
            "a-real-attack-gives-each-creature-the-difference-to-its-base-power",
        ],
    ),
];

/// The module each wrong compile breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CountersEachFirstNumber, "gx-compile::routine::counters_each"),
    (M::CountersEachAsPower, "gx-compile::routine::counters_each"),
];

/// The toggle name a wrong compile turns on in `gx_compile::toggle`.
pub const fn toggle(m: M) -> &'static str {
    match m {
        M::CountersEachFirstNumber => "counters-each-first-number",
        M::CountersEachAsPower => "counters-each-as-power",
    }
}
