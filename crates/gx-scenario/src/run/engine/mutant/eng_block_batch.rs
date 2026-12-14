// group: EngBlockBatch + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_block_batch`: the engine point for
//! holding block-trigger observation to the closing batch of blocker
//! declaration (CR 509.1i, 509.2a, 509.3a). A variant is a one-line wrong
//! branch behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine
//! points"). Compiled in a debug build only.

group! {
    EngBlockBatch;
    /// Observes each declared blocker in its own event batch instead of
    /// holding block-trigger observation to the closing batch (CR 509.1i,
    /// 509.2a, 509.3a).
    BlockTriggerPerBlocker,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::BlockTriggerPerBlocker, "block-trigger-per-blocker")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::BlockTriggerPerBlocker,
    &["509.1i", "509.2a", "509.3a"],
    &["block-triggers-observe-the-whole-declaration"],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(
    M::BlockTriggerPerBlocker,
    "gx-core::control::combat::block",
)];
