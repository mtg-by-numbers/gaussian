// group: EngTurnChoices + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_turn_choices`: the engine point for
//! the `Turn` frame's real-choice count (CR 733.3). A variant is a one-line
//! wrong branch in `gx-core` behind `gx_state::mutant::on("name")`;
//! `CoreEngine` turns the `POINTS` name on for each engine call
//! (docs/hld/16-scenarios.md, "Engine points"). Compiled in a debug build only.

group! {
    EngTurnChoices;
    /// A priority pass counts as a real choice, so the count runs past the
    /// choices the turn made (CR 733.3).
    TurnChoicesCountsPasses,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::TurnChoicesCountsPasses, "turn-choices-counts-passes")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::TurnChoicesCountsPasses,
    &["733.3"],
    &["a-turn-counts-the-real-choices-and-not-the-passes"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::TurnChoicesCountsPasses, "gx-core::control::loops")];
