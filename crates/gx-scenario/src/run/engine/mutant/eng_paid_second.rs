// group: EngPaidSecond + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_paid_second`: engine points for an
//! activated ability that reads two numbers of the creature its cost
//! sacrificed (CR 602.2b, 400.7j, 608.2h). Each is a wrong branch in
//! `gx-core::control::activate::costs::power_x`, behind
//! `gx_state::mutant::on("name")`; compiled in a debug build only.

group! {
    EngPaidSecond;
    /// The second number is the first one again, not its own property
    /// (wrong, CR 602.2b).
    PaidSecondNumberIsTheFirst,
    /// Power and toughness trade places between the two numbers
    /// (wrong, CR 400.7j).
    PaidNumbersSwapped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (
        M::PaidSecondNumberIsTheFirst,
        "paid-second-number-is-the-first",
    ),
    (M::PaidNumbersSwapped, "paid-numbers-swapped"),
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
];
