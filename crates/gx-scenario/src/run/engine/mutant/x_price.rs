// group: XPrice + SCOPED + POINTS + HOMES
//! `gx-scenario::run::engine::mutant::x_price`: wrong engines for the price of a spell
//! with `{X}` while a cost modifier reads its mana value (CR 202.3e, 601.2f). Each engine point is
//! a cold `gx_state::mutant::on` point in `gx-core`. Debug builds only.

group! {
    XPrice;
    /// The total is taken to rise with X, whatever the modifiers read (wrong, CR 202.3e).
    XPriceAlwaysRises,
    /// What a target adds to the cost is not asked where the price differs with X (wrong, CR 601.2f).
    TargetTaxUnreadByX,
    /// No X is asked above the one from which the price rises, whatever the targets need (wrong, CR
    /// 601.2c).
    HigherXUnasked,
    /// An X that is also paid in life is priced in mana alone (wrong, CR 107.3a, 119.4).
    LifeOfXUnread,
    /// A kicker is asked at an X that leaves no legal target too (wrong, CR 601.2c).
    KickerAtAnyX,
    /// Restricted mana reads the mana value of a spell with X as if X were 0 (wrong, CR 202.3e, 106.6).
    RestrictedManaReadsXAsZero,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::XPriceAlwaysRises, "x-price-always-rises"),
    (M::TargetTaxUnreadByX, "x-price-target-tax-unread"),
    (M::HigherXUnasked, "x-price-no-higher-x"),
    (M::LifeOfXUnread, "x-price-leg-unread"),
    (M::KickerAtAnyX, "x-price-at-any-x"),
    (
        M::RestrictedManaReadsXAsZero,
        "restricted-mana-reads-x-as-zero",
    ),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::XPriceAlwaysRises,
        &["601.2f"],
        &[
            "a-real-x-that-lifts-the-mana-value-is-announced-past-the-mana",
            "a-real-spell-only-a-higher-x-makes-payable-is-castable",
            "a-real-spell-whose-target-needs-a-higher-x-is-castable-at-its-price",
            "a-real-x-between-two-payable-ones-is-not-offered",
            "a-real-buyback-only-a-higher-x-makes-payable-is-offered",
        ],
    ),
    (
        M::TargetTaxUnreadByX,
        &["601.2f"],
        &[
            "a-real-spell-whose-one-target-is-taxed-at-the-x-it-needs-is-not-castable",
            "a-real-x-whose-one-target-is-taxed-past-the-mana-is-not-offered",
        ],
    ),
    (
        M::HigherXUnasked,
        &["601.2f"],
        &["a-real-spell-whose-target-needs-more-x-than-the-reduction-is-castable"],
    ),
    (
        M::LifeOfXUnread,
        &["601.2f"],
        &["a-real-spell-whose-payable-x-costs-more-life-than-there-is-is-not-castable"],
    ),
    (
        M::KickerAtAnyX,
        &["601.2f"],
        &["a-real-buyback-that-no-x-with-a-target-pays-for-is-not-offered"],
    ),
    (
        M::RestrictedManaReadsXAsZero,
        &["106.6"],
        &[
            "a-real-x-of-two-is-paid-with-mana-for-spells-of-mana-value-four",
            "a-real-spell-only-an-x-of-two-makes-payable-is-castable",
        ],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::XPriceAlwaysRises,
        "gx-core::control::cast::costmods::by_x",
    ),
    (
        M::TargetTaxUnreadByX,
        "gx-core::control::cast::costmods::by_x",
    ),
    (M::HigherXUnasked, "gx-core::control::cast::costmods::by_x"),
    (M::LifeOfXUnread, "gx-core::control::cast::costmods::by_x"),
    (M::KickerAtAnyX, "gx-core::control::cast::costmods::by_x"),
    (
        M::RestrictedManaReadsXAsZero,
        "gx-core::control::cast::costmods::by_x",
    ),
];
