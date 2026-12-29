// group: NearestOpponent + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::nearest_opponent`: wrong engines of attacks that go only to the nearest
//! opponent in a chosen direction (CR 508.1c, 607.2d, 802.3a).

group! {
    NearestOpponent;
    /// The chosen direction is not read: it is always the player on the left (wrong, CR 607.2d).
    AlwaysLeft,
    /// A player who has left the game is still the nearest (wrong, CR 800.4a).
    GoneStaysNearest,
    /// That player's planeswalkers may not be attacked (wrong, CR 802.3a).
    PlayersAlone,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::AlwaysLeft, "nearest-is-always-left"),
    (M::GoneStaysNearest, "nearest-may-have-left"),
    (M::PlayersAlone, "nearest-without-planeswalkers"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario file stems each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::AlwaysLeft,
        &["802.3a"],
        &[
            "a-real-creature-sends-each-attack-to-the-right",
            "two-real-creatures-that-disagree-on-the-direction-let-nobody-attack",
        ],
    ),
    (
        M::GoneStaysNearest,
        &["802.3a"],
        &["a-real-creature-sends-each-attack-to-the-nearest-player-on-the-left"],
    ),
    (
        M::PlayersAlone,
        &["802.3a"],
        &["a-real-creature-sends-each-attack-to-the-nearest-player-on-the-left"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (
        M::AlwaysLeft,
        "gx-core::control::combat::checks::attack_where",
    ),
    (
        M::GoneStaysNearest,
        "gx-core::control::combat::checks::attack_where",
    ),
    (
        M::PlayersAlone,
        "gx-core::control::combat::checks::attack_where",
    ),
];
