// group: PickList + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::pick_list`: wrong engines of the pick lists
//! devour and amplify ask (CR 702.82a, 702.38a; #4969), engine points in
//! `gx-core::control::replace::entry::devour` (`POINTS`). Debug builds only.

group! {
    PickList;
    /// Counters once, not for each pick (wrong, CR 702.82a, 702.38a).
    PickCountersFlat,
    /// The creatures picked are not sacrificed (wrong, CR 702.82a).
    DevourSacrificeSkipped,
    /// Any card of the hand is offered (wrong, CR 702.38a).
    AmplifyOffersAnyCard,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::PickCountersFlat, "devour-counters-flat"),
    (M::DevourSacrificeSkipped, "devour-sacrifice-skipped"),
    (M::AmplifyOffersAnyCard, "amplify-offers-any-card"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped: CR ids and the scenario stems each must kill on an `[expect]`
/// fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::PickCountersFlat,
        &["702.82a", "702.38a"],
        &[
            "devour-sacrifices-picked-creatures-for-counters",
            "amplify-reveals-cards-that-share-a-creature-type",
        ],
    ),
    (
        M::DevourSacrificeSkipped,
        &["702.82a"],
        &["devour-sacrifices-picked-creatures-for-counters"],
    ),
    (
        M::AmplifyOffersAnyCard,
        &["702.38a"],
        &["amplify-reveals-cards-that-share-a-creature-type"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::PickCountersFlat, "gx-core::control::replace::entry::devour"),
    (M::DevourSacrificeSkipped, "gx-core::control::replace::entry::devour"),
    (M::AmplifyOffersAnyCard, "gx-core::control::replace::entry::devour"),
];
