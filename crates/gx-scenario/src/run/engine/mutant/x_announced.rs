// group: XAnnounced + HOMES + SCOPED + POINTS
//! Engine points: the values of X a cast offers (CR 107.3b, 202.3e, 601.2b, 601.2c), each a
//! one-line wrong branch in `gx-core::control::cast` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call (docs/hld/16-scenarios.md,
//! "Engine points"). Compiled in a debug build only.

group! {
    XAnnounced;
    /// X is offered as if it did not change the spell's mana value, so an X at which too
    /// few targets are legal is offered, and a cast only a higher X has targets for is not
    /// listed (CR 202.3e, 601.2b, 601.2c broken).
    XIgnoresOwnManaValue,
    /// A card cast for {2} instead of its mana cost still has its X announced (CR 107.3b,
    /// 118.9 broken).
    HeldForTwoAnnouncesX,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::XIgnoresOwnManaValue, "x-ignores-the-spells-mana-value"),
    (M::HeldForTwoAnnouncesX, "held-cast-for-two-announces-x"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::XIgnoresOwnManaValue,
        &["702.16b"],
        &[
            "an-x-that-raises-the-mana-value-past-a-protection-is-offered-and-no-lower-one",
            "x-is-not-offered-past-the-mana-value-its-only-target-is-protected-from",
            "x-is-offered-only-where-enough-targets-are-legal-at-the-mana-value-it-gives",
        ],
    ),
    (
        M::HeldForTwoAnnouncesX,
        &["107.3b"],
        &["a-card-cast-for-two-instead-of-its-mana-cost-has-x-zero"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::XIgnoresOwnManaValue,
        "gx-core::control::cast::candidates",
    ),
    (M::HeldForTwoAnnouncesX, "gx-core::control::cast::origin"),
];
