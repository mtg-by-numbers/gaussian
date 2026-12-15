// group: CastZoneEvent + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cast_zone_event`: the engine point of a
//! trigger on a spell cast from a named zone and of a cost modifier over such spells (CR 601.2a,
//! 601.2f, 603.2, [`POINTS`]).

group! {
    CastZoneEvent;
    /// The event's cast zone is not tested: a spell cast from anywhere passes
    /// "cast from exile" (wrong, CR 601.2a, 603.2).
    CastZoneOfEventIgnored,
    /// A cost modifier over spells cast from a zone holds for a spell cast from any zone:
    /// "cast from your graveyard" reduces a hand cast too (wrong, CR 601.2a, 601.2f).
    CastFromOfCostIgnored,
    /// A cost modifier that counts the caster's permanents of a type (granted affinity, CR
    /// 702.41a) counts every player's (wrong, CR 601.2f).
    GrantedAffinityCountsEveryController,
}

/// The `gx_state::mutant::on` name each engine-point variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CastZoneOfEventIgnored, "cast-zone-of-event-ignored"),
    (M::CastFromOfCostIgnored, "cast-from-of-cost-ignored"),
    (
        M::GrantedAffinityCountsEveryController,
        "granted-affinity-counts-every-controller",
    ),
];

/// No mutation here is rule-wide: it applies to its scoped scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CastZoneOfEventIgnored,
        &["601.2a"],
        &[
            "a-real-cast-from-exile-trigger-hears-only-the-spell-cast-from-exile",
            "a-real-draw-on-a-cast-from-your-graveyard-hears-only-that-cast",
        ],
    ),
    (
        M::CastFromOfCostIgnored,
        &["601.2f"],
        &["spells-cast-from-your-graveyard-cost-less-but-the-same-card-from-hand-does-not"],
    ),
    (
        M::GrantedAffinityCountsEveryController,
        &["601.2f"],
        &["spells-you-cast-have-affinity-for-artifacts-counts-only-your-artifacts"],
    ),
];

/// The module each mutation breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CastZoneOfEventIgnored, "gx-core::trigger::cond"),
    (M::CastFromOfCostIgnored, "gx-core::control::cast::costmods"),
    (
        M::GrantedAffinityCountsEveryController,
        "gx-core::control::cast::costmods",
    ),
];

/// The wrong-lowering toggle of a variant (none: an engine point).
pub const fn toggle(_m: M) -> Option<&'static str> {
    None
}
