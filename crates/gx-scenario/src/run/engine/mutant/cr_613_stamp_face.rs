//! `gx-scenario::run::engine::mutant::cr_613_stamp_face`: engine point for CR 613.7f (turning a permanent face up restamps it). A variant is a
//! one-line wrong branch in `gx-state` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    Cr613StampFace;
    /// A permanent keeps its old timestamp when it turns face up (CR 613.7f).
    FaceTurnKeepsTimestamp,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::FaceTurnKeepsTimestamp, "face-turn-keeps-timestamp"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::FaceTurnKeepsTimestamp,
        &["613.7f"],
        &["turning-face-up-restamps-the-permanent"],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::FaceTurnKeepsTimestamp, "gx-state::event::emit::faces"),
];
