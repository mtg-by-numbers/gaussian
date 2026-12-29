// group: PairEvents + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::pair_events`: wrong engines of an act of one object on
//! another: it crews, saddles or enlists it (CR 702.122b, 702.171c, 702.154c).

group! {
    PairEvents;
    /// No act of one object on another is written (wrong, CR 603.2, 702.122b).
    ActOnAnotherUnwritten,
    /// A creature that saddles a permanent crews it (wrong, CR 702.171c).
    SaddlesIsCrews,
    /// Creatures that crew together do it once (wrong, CR 702.122b, 603.2).
    CrewTogetherOnce,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ActOnAnotherUnwritten, "act-on-another-unwritten"),
    (M::SaddlesIsCrews, "saddles-is-crews"),
    (M::CrewTogetherOnce, "crew-together-once"),
];

/// No mutation here is rule-wide: each applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ActOnAnotherUnwritten,
        &["702.122b", "702.154c", "702.171c", "607.2d"],
        &[
            "a-real-creature-card-drawn-first-in-a-turn-is-shown-and-draws-a-card",
            "a-real-creature-that-crews-gives-the-vehicle-first-strike",
            "a-real-attacker-that-enlists-a-creature-scries",
            "a-real-creature-that-saddles-or-crews-gives-flying",
        ],
    ),
    (
        M::SaddlesIsCrews,
        &["702.171c"],
        &["a-real-creature-that-saddles-or-crews-gives-flying"],
    ),
    (
        M::CrewTogetherOnce,
        &["702.122b"],
        &["two-real-creatures-that-crew-together-each-trigger"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ActOnAnotherUnwritten, "gx-core::act::acts_on"),
    (M::SaddlesIsCrews, "gx-core::control::activate"),
    (M::CrewTogetherOnce, "gx-core::control::activate"),
];
