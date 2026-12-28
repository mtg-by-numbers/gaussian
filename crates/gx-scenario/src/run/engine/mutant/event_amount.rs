// group: EventAmountRead + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::event_amount`: the wrong engines of "that much" where a
//! trigger's target or number reads the amount of its event (CR 603.2, 608.2h;
//! docs/hld/16-scenarios.md).

group! {
    EventAmountRead;
    /// A target's test against the amount of the trigger's event reads 0 (CR 603.2, 608.2h).
    EventAmountOperandZero,
    /// A scry says it looked at as many cards as it named, not at those there were (CR 701.22a).
    ScryAmountNamed,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EventAmountOperandZero, "event-amount-operand-reads-zero"),
    (M::ScryAmountNamed, "scry-amount-is-the-number-named"),
];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EventAmountOperandZero,
        &["603.3d"],
        &[
            "a-real-hit-returns-a-creature-card-no-dearer-than-the-damage-dealt",
            "a-real-vehicle-returns-a-card-no-dearer-than-the-x-it-was-cast-with",
            "a-real-when-you-do-returns-a-card-of-the-mana-value-just-paid",
            "a-real-when-you-do-casts-a-spell-of-the-mana-value-just-paid",
        ],
    ),
    (
        M::ScryAmountNamed,
        &["701.22a", "601.2c"],
        &[
            "a-real-scry-counts-the-cards-looked-at-not-the-number-named",
            "a-real-scry-names-up-to-as-many-targets-as-the-cards-looked-at",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EventAmountOperandZero, "gx-core::filter_cx::read"),
    (M::ScryAmountNamed, "gx-core::exec::library::scry"),
];
