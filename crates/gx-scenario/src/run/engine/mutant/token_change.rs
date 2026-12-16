// group: TokenChange + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::token_change`: the engine points
//! ([`POINTS`]) of a replacement that changes the tokens a player creates
//! (issue 4800; CR 614.1a, 111.1).

group! {
    TokenChange;
    /// A rider token ("plus an additional token", "that many ... instead") is
    /// never made (wrong, CR 614.1a).
    RiderDropped,
    /// "Plus an additional token" adds one for each token the effect makes, not
    /// one for the event (wrong, CR 614.1a, 614.5).
    PlusForEachRow,
    /// A doubler makes no copy of a creation: the count stays (wrong, CR
    /// 614.1a, 111.1).
    CopyNotMade,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::RiderDropped, "token-rider-dropped"),
    (M::PlusForEachRow, "token-plus-for-each-row"),
    (M::CopyNotMade, "token-copy-not-made"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::RiderDropped,
        &["614.1a"],
        &[
            "an-extra-token-replacement-adds-one-token-to-the-event",
            "a-token-replacement-makes-the-other-token-in-place-of-the-event-tokens",
        ],
    ),
    (
        M::PlusForEachRow,
        &["614.1a"],
        &["an-extra-token-replacement-adds-one-token-to-the-event"],
    ),
    (
        M::CopyNotMade,
        &["614.1a"],
        &[
            "a-token-doubler-makes-twice-the-tokens",
            "an-extra-token-keeps-the-attacking-flag-of-the-original",
        ],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::RiderDropped, "gx-core::replace"),
    (M::PlusForEachRow, "gx-core::replace"),
    (M::CopyNotMade, "gx-core::replace"),
];
