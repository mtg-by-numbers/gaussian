// group: PackedRows + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::packed_rows`: the engine point for a batch whose rows are
//! packed at a question (`gx-core::control::replace::packed`; CR 614.12a, 616.1f). A variant is a
//! one-line wrong branch in `gx-core` behind `gx_state::mutant::on("name")`; `CoreEngine` turns the
//! `POINTS` name on for each engine call (docs/hld/16-scenarios.md, "Engine points"). Compiled in a
//! debug build only.

group! {
    PackedRows;
    /// The last packed row is lost when the batch goes on after the answer.
    PackedRowDropped,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[(M::PackedRowDropped, "packed-row-dropped")];

/// No engine point is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[(
    M::PackedRowDropped,
    &["614.12a"],
    &[
        "a-real-riot-choice-among-very-many-tokens-keeps-every-token",
        "devours-after-hundreds-of-creatures-are-asked-in-turn-order",
    ],
)];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[(M::PackedRowDropped, "gx-core::control::replace")];
