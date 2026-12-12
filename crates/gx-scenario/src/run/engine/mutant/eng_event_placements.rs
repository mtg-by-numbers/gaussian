// group: EngEventPlacements + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_event_placements`: engine points for
//! the object a cast trigger's event names and for several counter
//! placements in one batch (CR 603.2, 601.2i, 608.2f, 122.1). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngEventPlacements;
    /// A cast trigger's event group names the trigger's own source instead of
    /// the spell that was cast (CR 603.2, 601.2i broken).
    CastSubjectReadsSource,
    /// A counter put in an open batch after another staged event is dropped,
    /// so the second placement of one instruction never happens (CR 608.2f,
    /// 122.1 broken).
    SecondPlacementDropped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::CastSubjectReadsSource, "cast-subject-reads-source"),
    (M::SecondPlacementDropped, "second-placement-dropped"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CastSubjectReadsSource,
        &["608.2h"],
        &["a-cast-trigger-reads-the-power-of-the-spell"],
    ),
    (
        M::SecondPlacementDropped,
        &["608.2f"],
        &["two-counter-placements-are-one-instruction-reading-power-first"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::CastSubjectReadsSource, "gx-core::trigger::observe"),
    (M::SecondPlacementDropped, "gx-core::exec::seat_ops"),
];
