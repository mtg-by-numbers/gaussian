// group: EngPaidSecond + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_paid_second`: engine points for an
//! activated ability or a spell that reads numbers of the creature its cost
//! sacrificed (CR 602.2b, 400.7j, 608.2h, 107.1b). Each is a wrong branch in
//! `gx-core::control::activate::costs::power_x` or `cast::paid_cost`, behind
//! `gx_state::mutant::on("name")`; compiled in a debug build only.

group! {
    EngPaidSecond;
    /// The second number is the first one again, not its own property
    /// (wrong, CR 602.2b).
    PaidSecondNumberIsTheFirst,
    /// Power and toughness trade places between the two numbers
    /// (wrong, CR 400.7j).
    PaidNumbersSwapped,
    /// The second number a spell reads of the creature it took is not written (wrong, CR 400.7j).
    SpellSecondNumberUnwritten,
    /// A number below 0 that a cost read of what it took is 0 in a comparison too (wrong, CR 107.1b).
    PaidNumberBelowZeroIsZero,
    /// A number below 0 that a cost read of what it took is a very great one (wrong, CR 107.1b).
    PaidNumberBelowZeroIsGreat,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::PaidSecondNumberIsTheFirst,
        "paid-second-number-is-the-first",
    ),
    (M::PaidNumbersSwapped, "paid-numbers-swapped"),
    (
        M::SpellSecondNumberUnwritten,
        "spell-second-number-unwritten",
    ),
    (
        M::PaidNumberBelowZeroIsZero,
        "paid-number-below-zero-is-zero",
    ),
    (
        M::PaidNumberBelowZeroIsGreat,
        "paid-number-below-zero-is-great",
    ),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PaidSecondNumberIsTheFirst,
        &["400.7j", "608.2h"],
        &[
            "an-ability-reads-two-numbers-of-the-creature-it-sacrificed",
            "a-pumped-creature-is-read-as-pumped-when-it-is-sacrificed",
        ],
    ),
    (
        M::PaidNumbersSwapped,
        &["400.7j", "608.2h"],
        &[
            "an-ability-reads-two-numbers-of-the-creature-it-sacrificed",
            "a-pumped-creature-is-read-as-pumped-when-it-is-sacrificed",
        ],
    ),
    (
        M::SpellSecondNumberUnwritten,
        &["400.7j"],
        &["a-real-spell-reads-two-numbers-of-the-creature-it-sacrificed"],
    ),
    (
        M::PaidNumberBelowZeroIsZero,
        &["107.1b"],
        &[
            "a-real-lesson-that-took-a-power-below-zero-returns-no-card-of-power-zero",
            "a-real-lesson-compares-a-power-that-counters-put-below-zero",
        ],
    ),
    (
        M::PaidNumberBelowZeroIsGreat,
        &["107.1b"],
        &["a-real-ability-takes-a-power-below-zero-as-zero-life-lost"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::PaidSecondNumberIsTheFirst,
        "gx-core::control::activate::costs::power_x",
    ),
    (
        M::PaidNumbersSwapped,
        "gx-core::control::activate::costs::power_x",
    ),
    (
        M::SpellSecondNumberUnwritten,
        "gx-core::control::cast::paid_cost",
    ),
    (
        M::PaidNumberBelowZeroIsZero,
        "gx-core::control::cast::paid_cost",
    ),
    (
        M::PaidNumberBelowZeroIsGreat,
        "gx-core::control::cast::paid_cost",
    ),
];
