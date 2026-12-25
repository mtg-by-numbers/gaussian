// group: BeamMeUpPoints + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::beam_me_up_points`: the engine points of beam me up (CR 702.196a).

group! {
    BeamMeUpPoints;
    /// A filter that asks for flashback finds beam me up too (wrong, CR 702.196a).
    ReadsAsFlashback,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::ReadsAsFlashback, "beam-up-reads-as-flashback"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Each wrong engine, its CR id and the scenario stem it must fail.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::ReadsAsFlashback, &["702.196a"], &["a-real-sweep-of-flashback-cards-leaves-a-card-with-beam-me-up"]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::ReadsAsFlashback, "gx-view::chars::subtype"),
];
