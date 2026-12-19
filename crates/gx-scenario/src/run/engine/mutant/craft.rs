// group: Craft + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::craft`: wrong engines for craft (CR 702.167).

group! {
    Craft;
    /// Craft reads the battlefield only (CR 702.167a). Point `craft-yard-unread`.
    GraveyardUnread,
    /// Craft may take an opponent's permanent (CR 702.167a). Point `craft-opponents-permanents`.
    OpponentsPermanents,
    /// Craft has no sorcery limit (CR 602.5d). Front toggle `craft-any-time`.
    AnyTime,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::GraveyardUnread, "craft-yard-unread"),
    (M::OpponentsPermanents, "craft-opponents-permanents"),
];

/// The compile toggle a wrong compile of this group turns on.
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::AnyTime => Some("craft-any-time"),
        M::GraveyardUnread | M::OpponentsPermanents => None,
    }
}

/// No wrong engine here is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GraveyardUnread,
        &["702.167a", "702.167b"],
        &["a-real-craft-takes-its-material-from-your-graveyard"],
    ),
    (
        M::OpponentsPermanents,
        &["702.167a", "702.167b"],
        &["a-real-craft-exiles-itself-and-an-artifact-you-control-and-returns-transformed"],
    ),
    (
        M::AnyTime,
        &["702.167a"],
        &["a-real-craft-is-not-offered-without-a-material-or-off-sorcery-timing"],
    ),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::GraveyardUnread, "gx-core::control::activate::costs::yard"),
    (M::OpponentsPermanents, "gx-core::control::activate::costs::yard"),
    (M::AnyTime, "gx-front::lower::lanes::craft"),
];
