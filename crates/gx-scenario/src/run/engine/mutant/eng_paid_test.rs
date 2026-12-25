// group: EngPaidTest + POINTS + HOMES + SCOPED
//! `gx-scenario::run::engine::mutant::eng_paid_test`: the engine points for the tests an
//! activated ability makes of the object its cost paid (CR 400.7j, 608.2h). Compiled in a
//! debug build only.

group! {
    EngPaidTest;
    /// The object paid passes no test (wrong, CR 400.7j).
    PaidTestsNeverHold,
    /// The object paid passes every test (wrong, CR 400.7j).
    PaidTestsAlwaysHold,
    /// Two tests of one object answer for each other (wrong, CR 400.7j).
    TwoPaidTestsSwapped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PaidTestsNeverHold, "paid-tests-never-hold"),
    (M::PaidTestsAlwaysHold, "paid-tests-always-hold"),
    (M::TwoPaidTestsSwapped, "paid-tests-swapped"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PaidTestsNeverHold,
        &["400.7j"],
        &[
            "a-real-paid-creature-of-the-type-adds-the-counter",
            "a-real-paid-creature-is-tested-as-it-last-was",
            "a-real-paid-creature-exiled-as-it-is-paid-still-counts",
            "a-real-two-tests-of-the-creature-paid-are-apart",
            "a-real-discarded-land-deals-the-damage",
            "a-real-random-discard-of-two-colours-doubles-the-damage",
        ],
    ),
    (
        M::PaidTestsAlwaysHold,
        &["400.7j"],
        &[
            "a-real-paid-creature-of-the-type-adds-the-counter",
            "a-real-two-tests-of-the-creature-paid-are-apart",
            "a-real-discarded-land-deals-the-damage",
            "a-real-random-discard-of-two-colours-doubles-the-damage",
        ],
    ),
    (
        M::TwoPaidTestsSwapped,
        &["400.7j"],
        &["a-real-two-tests-of-the-creature-paid-are-apart"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::PaidTestsNeverHold,
        "gx-core::control::activate::costs::power_x",
    ),
    (
        M::PaidTestsAlwaysHold,
        "gx-core::control::activate::costs::power_x",
    ),
    (
        M::TwoPaidTestsSwapped,
        "gx-core::control::activate::costs::power_x",
    ),
];
