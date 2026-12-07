//! `gx-scenario::run::engine::mutant::eng_transform`: engine points for the
//! "transformed permanent" status (CR 701.27h). A variant is a one-line wrong
//! branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the `POINTS`
//! name on for each engine call (docs/hld/16-scenarios.md, "Engine points").
//! Compiled in a debug build only.

group! {
    EngTransform;
    /// A permanent turned back to its front face keeps the transformed status,
    /// so it still reads as a transformed permanent (CR 701.27h).
    TransformedStatusSticks,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::TransformedStatusSticks, "transformed-status-sticks")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

const FRONT_AGAIN: &str = "a-permanent-turned-back-to-its-front-face-is-not-transformed";

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(M::TransformedStatusSticks, &["701.27h"], &[FRONT_AGAIN])];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::TransformedStatusSticks, "gx-state::event::emit::faces")];
