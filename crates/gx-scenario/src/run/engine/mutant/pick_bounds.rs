// group: PickBounds + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::pick_bounds`: wrong engines of a pick
//! list's bounds (CR 101.3, 608.2d, 609.3). Each is a one-line wrong branch in
//! `gx-core::control::choose`'s listing behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.
//! The `pick-bounds` template kills both; the scoped scenarios are hand-written.

group! {
    PickBounds;
    /// A pick list lists an object it has already picked (wrong, CR 608.2d).
    PickOfferedAgain,
    /// A pick list lists `DONE` before its minimum is picked (wrong, CR 101.3, 609.3).
    PickDoneEarly,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PickOfferedAgain, "pick-offered-again"),
    (M::PickDoneEarly, "pick-done-before-min"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PickOfferedAgain,
        &["701.23b", "701.20a"],
        &[
            "a-search-for-any-number-takes-some-or-none",
            "reveal-the-top-x-put-any-number-the-rest-to-the-graveyard",
        ],
    ),
    (
        M::PickDoneEarly,
        &["701.23", "701.20a", "401.4", "702.66a"],
        &[
            "a-search-for-a-quantity-must-find",
            "delve-exiles-graveyard-cards-to-pay",
            "a-revealed-top-card-that-passes-must-be-taken",
            "look-take-one-of-four-rest-to-the-graveyard",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PickOfferedAgain, "gx-core::control::choose"),
    (M::PickDoneEarly, "gx-core::control::choose"),
];
