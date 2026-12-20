// group: EngCountUses + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_count_uses`: the engine point for an
//! activated ability whose most uses each turn is a count (CR 602.5, 602.5b),
//! whose uses are one tally rather than eight marks (#6436). A one-line wrong
//! branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngCountUses;
    /// The count is capped at the eight uses a fixed most keeps marks for, so
    /// a ninth use is refused however many permanents pass (CR 602.5b).
    ActCountUsesCapped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::ActCountUsesCapped, "act-count-uses-capped")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::ActCountUsesCapped,
    &["602.5"],
    &["a-real-ability-limited-by-a-count-is-used-nine-times"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::ActCountUsesCapped,
    "gx-core::control::activate::costs::requires",
)];
